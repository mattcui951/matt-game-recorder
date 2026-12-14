//! Match boundaries from the standalone Windows TFT client's local Unreal log.

use chrono::{DateTime, NaiveDateTime, Utc};
use std::collections::hash_map::DefaultHasher;
use std::fs::File;
use std::hash::Hasher;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub const GAME_EXE: &str = "TFTClient-Win64-Shipping.exe";
const LOG_GRACE: Duration = Duration::from_secs(10);
const MAX_LINE_BYTES: u64 = 8192;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Process {
    pid: u32,
    started: DateTime<Utc>,
}

#[derive(Default)]
pub struct Detector {
    process: Option<Process>,
    tail: LogTail,
    state: MatchState,
    unreadable_since: Option<Instant>,
}

impl Detector {
    pub fn poll(&mut self, pid: Option<u32>) -> Option<u32> {
        let Some(process) = pid.and_then(live_process) else {
            *self = Self::default();
            return None;
        };
        let path = std::env::var_os("LOCALAPPDATA")
            .map(|dir| PathBuf::from(dir).join(r"TFT\Saved\Logs\TFT.log"));
        self.poll_log(process, path.as_deref(), Instant::now())
    }

    fn poll_log(&mut self, process: Process, path: Option<&Path>, now: Instant) -> Option<u32> {
        if self.process != Some(process) {
            *self = Self {
                process: Some(process),
                ..Self::default()
            };
        }
        if path.is_some_and(|path| {
            self.tail
                .read(path, process.started, &mut self.state)
                .is_ok()
        }) {
            self.unreadable_since = None;
        } else if now.duration_since(*self.unreadable_since.get_or_insert(now)) >= LOG_GRACE {
            self.state.active = false;
        }
        self.state.active.then_some(process.pid)
    }
}

fn live_process(pid: u32) -> Option<Process> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let mut exit_code = 0;
    let alive = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let alive = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user)
            .is_ok()
            && GetExitCodeProcess(handle, &mut exit_code).is_ok()
            && exit_code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        alive
    };
    if !alive {
        return None;
    }
    // FILETIME counts 100 ns ticks since 1601-01-01 UTC.
    let ticks = combine_dwords(created.dwHighDateTime, created.dwLowDateTime)
        .checked_sub(116_444_736_000_000_000)?;
    let started = DateTime::from_timestamp(
        (ticks / 10_000_000) as i64,
        ((ticks % 10_000_000) * 100) as u32,
    )?;
    Some(Process { pid, started })
}

fn combine_dwords(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

#[derive(Default)]
struct LogTail {
    file_id: Option<(u32, u64)>,
    offset: u64,
    checkpoint: u64,
    skipping_line: bool,
}

impl LogTail {
    fn read(
        &mut self,
        path: &Path,
        started: DateTime<Utc>,
        state: &mut MatchState,
    ) -> io::Result<()> {
        // Open by path on each poll so a rename cannot leave us following the old file.
        let mut file = File::open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
            .map_err(io::Error::other)?;
        let file_id = (
            info.dwVolumeSerialNumber,
            combine_dwords(info.nFileIndexHigh, info.nFileIndexLow),
        );
        let length = combine_dwords(info.nFileSizeHigh, info.nFileSizeLow);
        let resume = self.offset != 0
            && self.file_id == Some(file_id)
            && length >= self.offset
            && checkpoint(&mut file, self.offset)? == self.checkpoint;
        let mut offset = if resume { self.offset } else { 0 };
        let mut skipping_line = resume && self.skipping_line;
        let mut updated = *state;
        let previous_offset = offset;
        if offset < length {
            file.seek(SeekFrom::Start(offset))?;
            let mut reader = BufReader::new((&mut file).take(length - offset));
            let mut line = Vec::new();
            while offset < length {
                line.clear();
                let read = (&mut reader)
                    .take(MAX_LINE_BYTES)
                    .read_until(b'\n', &mut line)?;
                if read == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let next_offset = offset + read as u64;
                if let Some(line) = line.strip_suffix(b"\n") {
                    if !skipping_line {
                        updated.observe(started, line);
                    }
                    skipping_line = false;
                } else if !skipping_line && read < MAX_LINE_BYTES as usize {
                    // Retry a short partial line from its beginning on the next poll.
                    if next_offset < length {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    break;
                } else {
                    skipping_line = true;
                }
                offset = next_offset;
            }
        }
        let checkpoint = if offset == 0 {
            0
        } else if offset == previous_offset {
            self.checkpoint
        } else {
            checkpoint(&mut file, offset)?
        };
        *self = Self {
            file_id: Some(file_id),
            offset,
            checkpoint,
            skipping_line,
        };
        *state = updated;
        Ok(())
    }
}

// A rewrite can grow past the previous offset between polls. Check a small overlap
// to detect this without retaining raw log bytes or rereading the complete file.
fn checkpoint(file: &mut File, offset: u64) -> io::Result<u64> {
    let mut bytes = [0; 128];
    let count = offset.min(bytes.len() as u64) as usize;
    file.seek(SeekFrom::Start(offset - count as u64))?;
    file.read_exact(&mut bytes[..count])?;
    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes[..count]);
    Ok(hasher.finish())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Boundary {
    Start,
    End,
}

#[derive(Clone, Copy, Default)]
struct MatchState {
    active: bool,
    latest: Option<(DateTime<Utc>, Boundary)>,
}

impl MatchState {
    fn observe(&mut self, started: DateTime<Utc>, line: &[u8]) {
        if let Some(marker @ (time, boundary)) = parse_boundary(line) {
            // Replacements can replay both starts and ends. Prefer the end if both share a tick.
            if time >= started && self.latest.is_none_or(|latest| marker > latest) {
                self.latest = Some(marker);
                self.active = boundary == Boundary::Start;
            }
        }
    }
}

fn parse_boundary(line: &[u8]) -> Option<(DateTime<Utc>, Boundary)> {
    let line = std::str::from_utf8(line).ok()?;
    let (time, message) = line
        .trim_end_matches('\r')
        .trim_start_matches('\u{feff}')
        .strip_prefix('[')?
        .split_once("][")?;
    let (frame, message) = message.split_once(']')?;
    if !digits(frame.trim()) {
        return None;
    }
    let boundary = if let Some(welcome) =
        message.strip_prefix("LogNet: Welcomed by server (Level: ")
    {
        let (level, game) = welcome.strip_suffix(')')?.split_once(", Game: ")?;
        if !level.starts_with('/') || level.contains(char::is_whitespace) || !standard_mode(game) {
            return None;
        }
        Boundary::Start
    } else {
        let lobby = message
            .strip_prefix("TFT: [Standalone] ")
            .or_else(|| message.strip_prefix("TFT: [Client] "))?;
        let (id, state) = lobby.strip_prefix("TFTLobbySubsystem_")?.split_once(": ")?;
        if !digits(id) {
            return None;
        }
        match state
            .strip_prefix("Entering LobbyState[ETFTLobbyState::")?
            .strip_suffix(']')?
        {
            "EndOfGameInterstitial"
            | "EndOfGameSummary"
            | "Frontend"
            | "Matchmaking"
            | "SoloMode" => Boundary::End,
            _ => return None,
        }
    };
    let time = NaiveDateTime::parse_from_str(time, "%Y.%m.%d-%H.%M.%S:%3f")
        .ok()?
        .and_utc();
    Some((time, boundary))
}

fn standard_mode(game: &str) -> bool {
    let Some((set, mode)) = game
        .strip_prefix("/Set_")
        .and_then(|p| p.split_once("/Modes/"))
    else {
        return false;
    };
    let Some((asset, class)) = mode.split_once('.') else {
        return false;
    };
    digits(set)
        && asset.strip_prefix("BP_Mode_Standard_") == Some(set)
        && class.strip_suffix("_C") == Some(asset)
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;

    const START: &str = "[2026.12.14-23.04.19:616][123]LogNet: Welcomed by server (Level: /Game/Maps/Empty, Game: /Set_19/Modes/BP_Mode_Standard_19.BP_Mode_Standard_19_C)";
    const IN_GAME: &str = "[2026.12.14-23.04.26:597][ 48]TFT: [Client] TFTLobbySubsystem_2147482221: Entering LobbyState[ETFTLobbyState::InGame]";
    const END: &str = "[2026.12.14-23.34.01:641][192]TFT: [Standalone] TFTLobbySubsystem_2147482221: Entering LobbyState[ETFTLobbyState::EndOfGameInterstitial]";

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("mgr-tft-{}.log", uuid::Uuid::new_v4()));
            fs::write(&path, []).unwrap();
            Self(path)
        }

        fn write(&self, contents: &str) {
            fs::write(&self.0, contents).unwrap();
        }

        fn append(&self, contents: &str) {
            let mut file = OpenOptions::new().append(true).open(&self.0).unwrap();
            file.write_all(contents.as_bytes()).unwrap();
        }

        fn poll(&self, detector: &mut Detector) -> Option<u32> {
            detector.poll_log(process(), Some(&self.0), Instant::now())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn process() -> Process {
        Process {
            pid: 123,
            started: DateTime::parse_from_rfc3339("2026-12-14T23:00:00Z")
                .unwrap()
                .to_utc(),
        }
    }

    #[test]
    fn attaches_mid_match_and_sees_more_than_one_game_in_one_process() {
        let fixture = Fixture::new();
        fixture.write(&format!("{START}\r\n{IN_GAME}\r\n"));
        let mut detector = Detector::default();
        assert_eq!(fixture.poll(&mut detector), Some(123));

        let reconnect = START.replace("23.04.19", "23.15.01");
        let exiting = END.replace("Entering LobbyState", "Exiting LobbyState");
        fixture.append(&format!("{reconnect}\n{exiting}\n"));
        assert_eq!(fixture.poll(&mut detector), Some(123));
        fixture.append(&format!("{END}\n{END}\n"));
        assert_eq!(fixture.poll(&mut detector), None);

        let next_game = START
            .replace("23.04.19", "23.44.19")
            .replace("Set_19", "Set_21")
            .replace("Standard_19", "Standard_21");
        fixture.append(&format!("{next_game}\n"));
        assert_eq!(fixture.poll(&mut detector), Some(123));
        assert_eq!(detector.poll(None), None);
    }

    #[test]
    fn ignores_prior_launch_even_before_rotation() {
        let fixture = Fixture::new();
        fixture.write(&format!("{START}\n{IN_GAME}\n"));
        let mut detector = Detector::default();
        assert_eq!(fixture.poll(&mut detector), Some(123));

        let current = Process {
            started: DateTime::parse_from_rfc3339("2026-12-14T23:20:00Z")
                .unwrap()
                .to_utc(),
            ..process()
        };
        assert_eq!(
            detector.poll_log(current, Some(&fixture.0), Instant::now()),
            None
        );
        fixture.append(&format!("{}\n", START.replace("23.04.19", "23.24.19")));
        assert_eq!(
            detector.poll_log(current, Some(&fixture.0), Instant::now()),
            Some(123)
        );
    }

    #[test]
    fn tutorial_and_unrelated_lines_are_inert() {
        let tutorial = START.replace(
            "/Set_19/Modes/BP_Mode_Standard_19.BP_Mode_Standard_19_C",
            "/Mode_NPE19/Mode/BP_Mode_NPE19Game1.BP_Mode_NPE19Game1_C",
        );
        let fake = START.replace("LogNet: ", "LogOther: pretend LogNet: ");
        let wrong_class = START.replace("19_C", "18_C");
        let malformed_frame = START.replace("[123]", "[fake]");
        let mut state = MatchState::default();
        for line in [
            tutorial.as_str(),
            fake.as_str(),
            wrong_class.as_str(),
            malformed_frame.as_str(),
            IN_GAME,
        ] {
            state.observe(process().started, line.as_bytes());
        }
        assert!(!state.active);
        assert!(state.latest.is_none());

        for lobby in ["EndOfGameSummary", "Frontend", "Matchmaking", "SoloMode"] {
            let mut state = MatchState::default();
            state.observe(process().started, START.as_bytes());
            let fake = END.replace("TFTLobbySubsystem_", "AnUnrelatedSubsystem_");
            state.observe(process().started, fake.as_bytes());
            assert!(state.active);
            let end = END.replace("EndOfGameInterstitial", lobby);
            state.observe(process().started, end.as_bytes());
            assert!(!state.active);
        }
    }

    #[test]
    fn reads_complete_lines_through_truncation_and_replacement() {
        let fixture = Fixture::new();
        let mut detector = Detector::default();
        fixture.write(START);
        assert_eq!(fixture.poll(&mut detector), None);
        fixture.append("\n");
        assert_eq!(fixture.poll(&mut detector), Some(123));

        // An in-place rewrite can already be longer when we see it again.
        fixture.write(&format!("{END}\n{IN_GAME}\n"));
        assert_eq!(fixture.poll(&mut detector), None);
        fixture.write("");
        assert_eq!(fixture.poll(&mut detector), None);
        let next_game = START.replace("23.04.19", "23.44.19");
        fixture.append(&format!("{next_game}\n"));
        assert_eq!(fixture.poll(&mut detector), Some(123));

        let rotated = Fixture::new();
        fs::rename(&fixture.0, &rotated.0).unwrap();
        fixture.write(&format!("{START}\n{END}\n"));
        assert_eq!(fixture.poll(&mut detector), Some(123));
        fixture.append(&format!("{}\n", END.replace("23.34.01", "23.54.01")));
        assert_eq!(fixture.poll(&mut detector), None);
    }

    #[test]
    fn oversized_line_cannot_smuggle_in_a_start() {
        let fixture = Fixture::new();
        let mut detector = Detector::default();
        fixture.write(&"x".repeat(MAX_LINE_BYTES as usize + 2));
        assert_eq!(fixture.poll(&mut detector), None);
        fixture.append(&format!("{START}\n"));
        assert_eq!(fixture.poll(&mut detector), None);
        fixture.append(&format!("{START}\n"));
        assert_eq!(fixture.poll(&mut detector), Some(123));
    }

    #[test]
    fn tolerates_a_read_lock_but_ends_when_the_log_stays_lost() {
        let fixture = Fixture::new();
        fixture.write(&format!("{START}\n"));
        let mut detector = Detector::default();
        assert_eq!(fixture.poll(&mut detector), Some(123));

        let lock = OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(&fixture.0)
            .unwrap();
        assert_eq!(fixture.poll(&mut detector), Some(123));
        drop(lock);
        assert_eq!(fixture.poll(&mut detector), Some(123));

        fs::remove_file(&fixture.0).unwrap();
        let now = Instant::now();
        assert_eq!(
            detector.poll_log(process(), Some(&fixture.0), now),
            Some(123)
        );
        assert_eq!(
            detector.poll_log(process(), Some(&fixture.0), now + LOG_GRACE),
            None
        );
        fixture.write(&format!("{START}\n"));
        assert_eq!(fixture.poll(&mut detector), None);
    }
}
