//! The recorder: one ffmpeg process encoding a window or monitor on the GPU, with audio fed
//! through a pipe. On Windows ffmpeg captures by itself (Windows Graphics Capture); on macOS
//! ScreenCaptureKit captures and hands ffmpeg raw frames through a FIFO (see `sck`). ffmpeg
//! writes fragmented MP4 to stdout; we split it into keyframe-aligned fragments and route them to:
//!   * a file (full match / full session), and/or
//!   * a ring buffer in RAM or on disk (highlights / manual clips), from which clips are cut
//!     by copying fragments, never re-encoding.

pub mod audio;
#[cfg(target_os = "macos")]
pub mod fifo;
pub mod fmp4;
#[cfg(target_os = "macos")]
pub mod sck;
#[cfg(windows)]
mod windows;

use crate::ffmpeg;
use crate::paths;
use crate::platform::hidden_command;
use anyhow::{bail, Context, Result};
use audio::{AudioConfig, AudioPipeline};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub enum Target {
    Window(isize),
    Monitor(isize),
}

#[derive(Clone, Debug)]
pub struct RingOptions {
    /// Keep fragments in memory (true) or in a temp file (false).
    pub in_ram: bool,
    pub temp_dir: PathBuf,
    /// Seconds of history always kept.
    pub keep_secs: f64,
}

#[derive(Clone, Debug)]
pub struct CaptureOptions {
    pub target: Target,
    pub fps: u32,
    /// Output frame size; None keeps the source size.
    pub size: Option<(u32, u32)>,
    /// When `size` is set: stretch (true) or fit with bars (false).
    pub stretch: bool,
    pub cursor: bool,
    pub border: bool,
    pub encoder: String,
    pub encoder_preset: String,
    pub bitrate_kbps: u32,
    pub audio: AudioConfig,
    pub webcam: Option<String>,
    /// Leave this app's windows out of a monitor recording (macOS; Windows hides them per window).
    pub exclude_self: bool,
    /// Write the whole recording here (fragmented while recording, finalized on stop).
    pub file: Option<PathBuf>,
    pub ring: Option<RingOptions>,
}

enum RingData {
    Mem(Arc<Vec<u8>>),
    Disk { piece: Arc<Piece>, offset: u64, len: usize },
}

/// One file of the disk buffer. It goes when the last fragment in it is let go.
struct Piece {
    file: File,
    path: PathBuf,
}

impl Drop for Piece {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

const PIECE_BYTES: u64 = 64 << 20;

/// The disk buffer, written in pieces so that old footage gives its space back.
struct DiskRing {
    dir: PathBuf,
    id: String,
    piece_bytes: u64,
    pieces: u64,
    /// The piece being written and its length.
    current: Option<(Arc<Piece>, u64)>,
}

impl DiskRing {
    fn new(dir: PathBuf, id: String, piece_bytes: u64) -> DiskRing {
        DiskRing { dir, id, piece_bytes, pieces: 0, current: None }
    }

    fn push(&mut self, bytes: &[u8]) -> std::io::Result<RingData> {
        if !self.current.as_ref().is_some_and(|(_, len)| len + bytes.len() as u64 <= self.piece_bytes) {
            self.pieces += 1;
            let path = self.dir.join(format!("buffer-{}-{}.tmp", self.id, self.pieces));
            let file = File::options().create(true).read(true).write(true).truncate(true).open(&path)?;
            self.current = Some((Arc::new(Piece { file, path }), 0));
        }
        let (piece, len) = self.current.as_mut().expect("a piece is open");
        (&piece.file).write_all(bytes)?;
        let offset = *len;
        *len += bytes.len() as u64;
        Ok(RingData::Disk { piece: piece.clone(), offset, len: bytes.len() })
    }
}

struct RingEntry {
    start: f64,
    data: RingData,
}

#[derive(Default)]
struct State {
    init: Vec<u8>,
    prev_start: f64,
    last_start: f64,
    last_arrival: Option<Instant>,
    fragments: u64,
    file: Option<File>,
    ring: VecDeque<RingEntry>,
    ring_disk: Option<DiskRing>,
    keep_secs: f64,
    pins: Vec<(u64, f64)>,
    next_pin: u64,
    error: Option<String>,
}

/// A failure's text starts with this when the drive refused the data.
pub const WRITE_FAILED: &str = "write failed";

/// Rewrite the fragmented `part` as `fin` for quick seeking. The rewrite is a second copy, so it
/// is skipped (`false`) when the drive has no room for it (`free`) beside the floor. A failed
/// rewrite leaves no partial file behind.
pub(crate) fn finalize(part: &Path, fin: &Path, free: Option<u64>) -> Result<bool> {
    let size = std::fs::metadata(part)?.len();
    if crate::space::below(free, size.saturating_add(crate::space::FLOOR)) {
        return Ok(false);
    }
    ffmpeg::remux_faststart(part, fin).inspect_err(|_| {
        let _ = std::fs::remove_file(fin);
    })?;
    Ok(true)
}

pub struct Recorder {
    child: Child,
    stdin: Option<ChildStdin>,
    audio: Option<AudioPipeline>,
    #[cfg(target_os = "macos")]
    video: Option<sck::Capture>,
    state: Arc<Mutex<State>>,
    reader: Option<JoinHandle<()>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    part_path: Option<PathBuf>,
    final_path: Option<PathBuf>,
    pub started: Instant,
}

pub struct Finished {
    pub file: Option<PathBuf>,
    pub duration: f64,
}

/// Delay between a frame being captured and its fragment reaching us, beyond one fragment
/// length (encoder lookahead, filter and mux queues). Measured on NVENC AV1 against an on-screen
/// wall clock with tools/mock_lol.py.
const CAPTURE_LAG: f64 = 2.5;

#[cfg(windows)]
pub(crate) fn prepare_windows_capture() {
    windows::prepare();
}

impl Recorder {
    pub fn start(opts: CaptureOptions) -> Result<Recorder> {
        Self::start_for_mode("direct", opts)
    }

    pub(crate) fn start_for_mode(_mode: &str, opts: CaptureOptions) -> Result<Recorder> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let audio = AudioPipeline::start(opts.audio.clone(), &id[..12])?;
        let encoder = ffmpeg::best_encoder(&opts.encoder);

        let mut cmd = hidden_command(paths::ffmpeg());
        cmd.args(["-hide_banner", "-loglevel", "warning", "-nostats"]);
        cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-thread_queue_size", "4096", "-i", audio.pipe_name()]);
        #[cfg(windows)]
        let graph = video_inputs(&opts, _mode, &encoder, &mut cmd);
        #[cfg(target_os = "macos")]
        let (graph, video) = video_inputs(&opts, &mut cmd, &audio, &id[..12])?;
        cmd.args(["-filter_complex", &graph, "-map", "[v]", "-map", "0:a"]);
        cmd.args(ffmpeg::video_encoder_args(&encoder, &opts.encoder_preset, opts.bitrate_kbps, opts.fps));
        cmd.args(ffmpeg::audio_encoder_args());
        // flush_packets: hand each fragment over the pipe as soon as it is complete, otherwise its
        // tail waits in ffmpeg's I/O buffer until the next fragment and the clock runs late.
        cmd.args(["-flush_packets", "1", "-f", "mp4", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "pipe:1"]);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        log::info!("starting capture with {encoder}: {graph}");
        let mut child = cmd.spawn().context(crate::i18n::ffmpeg_start_failed())?;

        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::default();
        {
            let tail = stderr_tail.clone();
            std::thread::Builder::new().name("ffmpeg-stderr".into()).spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                    #[cfg(windows)]
                    windows::log_stderr(&line);
                    #[cfg(not(windows))]
                    log::debug!("ffmpeg: {line}");
                    let mut t = tail.lock();
                    if t.len() >= 30 {
                        t.pop_front();
                    }
                    t.push_back(line);
                }
            })?;
        }

        let part_path = opts.file.as_ref().map(|f| f.with_extension("part.mp4"));
        let mut state = State { keep_secs: 0.0, ..Default::default() };
        if let Some(p) = &part_path {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            state.file = Some(File::create(p).with_context(|| format!("cannot create {}", p.display()))?);
        }
        if let Some(r) = &opts.ring {
            state.keep_secs = r.keep_secs;
            if !r.in_ram {
                std::fs::create_dir_all(&r.temp_dir)?;
                state.ring_disk = Some(DiskRing::new(r.temp_dir.clone(), id.clone(), PIECE_BYTES));
            }
        }
        let has_ring = opts.ring.is_some();
        let state = Arc::new(Mutex::new(state));
        let st = state.clone();
        let reader = std::thread::Builder::new().name("capture-reader".into()).spawn(move || {
            let mut r = fmp4::Fmp4Reader::new(BufReader::with_capacity(1 << 20, stdout));
            loop {
                match r.next_fragment() {
                    Ok(Some(frag)) => {
                        let mut s = st.lock();
                        if s.init.is_empty() {
                            s.init = r.init.clone();
                            let init = s.init.clone();
                            if let Some(f) = s.file.as_mut() {
                                let _ = f.write_all(&init);
                            }
                        }
                        if let Err(e) = s.file.as_mut().map_or(Ok(()), |f| f.write_all(&frag.bytes)) {
                            s.error = Some(format!("{WRITE_FAILED}: {e}"));
                        }
                        if has_ring {
                            push_ring(&mut s, frag.start, frag.bytes);
                        }
                        s.prev_start = s.last_start;
                        s.last_start = frag.start;
                        s.last_arrival = Some(Instant::now());
                        s.fragments += 1;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        st.lock().error = Some(format!("stream error: {e}"));
                        break;
                    }
                }
            }
            if let Some(f) = st.lock().file.as_mut() {
                let _ = f.flush();
            }
        })?;

        Ok(Recorder {
            child,
            stdin,
            audio: Some(audio),
            #[cfg(target_os = "macos")]
            video: Some(video),
            state,
            reader: Some(reader),
            stderr_tail,
            part_path,
            final_path: opts.file,
            started: Instant::now(),
        })
    }

    /// Current position in the recording, in seconds of video.
    pub fn now(&self) -> f64 {
        let s = self.state.lock();
        match s.last_arrival {
            // A fragment arrives one fragment length after its start plus the encode/mux pipeline
            // delay.
            Some(at) => s.last_start + s.frag_len() + CAPTURE_LAG + at.elapsed().as_secs_f64(),
            None => 0.0,
        }
    }

    pub fn is_producing(&self) -> bool {
        self.state.lock().fragments > 0
    }

    /// Error text if ffmpeg died or the stream broke.
    pub fn failure(&mut self) -> Option<String> {
        if let Some(e) = self.state.lock().error.clone() {
            return Some(e);
        }
        match self.child.try_wait() {
            Ok(Some(status)) => Some(format!("ffmpeg exited ({status}): {}", self.stderr_tail.lock().iter().cloned().collect::<Vec<_>>().join(" | "))),
            _ => None,
        }
    }

    /// Keep everything from `from` seconds on until `unpin` (used while a manual capture runs).
    pub fn pin(&self, from: f64) -> u64 {
        let mut s = self.state.lock();
        s.next_pin += 1;
        let id = s.next_pin;
        s.pins.push((id, from));
        id
    }

    pub fn unpin(&self, id: u64) {
        self.state.lock().pins.retain(|(p, _)| *p != id);
    }

    /// The oldest buffered second.
    pub fn buffered_from(&self) -> f64 {
        self.state.lock().ring.front().map_or(f64::MAX, |e| e.start)
    }

    /// Start writing the recording to `path` while capturing, buffered footage first.
    pub fn start_file(&mut self, path: PathBuf) -> Result<()> {
        let part = path.with_extension("part.mp4");
        begin_file(&mut self.state.lock(), &part)?;
        self.part_path = Some(part);
        self.final_path = Some(path);
        Ok(())
    }

    /// Stop writing the file begun by `start_file` and delete it.
    pub fn drop_file(&mut self) {
        self.state.lock().file = None;
        self.final_path = None;
        if let Some(part) = self.part_path.take() {
            if let Err(e) = std::fs::remove_file(&part) {
                log::warn!("could not delete {}: {e}", part.display());
            }
        }
    }

    /// Copy `[from, to]` out of the ring buffer into a finished mp4 at `output`.
    /// Returns the actual (start, end) covered, which are fragment-aligned.
    pub fn extract(&self, from: f64, to: f64, output: &Path) -> Result<(f64, f64)> {
        let tmp = output.with_extension("cut.mp4");
        let (start, end) = {
            let mut s = self.state.lock();
            if s.init.is_empty() || s.ring.is_empty() {
                bail!(tr!("Nothing is buffered yet. Try again in a moment.",
                    zh: "还没有缓存内容，请稍后再试。", tw: "還沒有快取內容，請稍後再試。",
                    es: "Todavía no hay nada en el búfer. Inténtalo de nuevo en un momento.", fr: "Rien n'est encore en mémoire tampon. Réessayez dans un instant.",
                    ja: "まだバッファーに何もありません。少ししてからもう一度お試しください。", ko: "아직 버퍼에 저장된 내용이 없습니다. 잠시 후 다시 시도하세요.", ru: "В буфере пока ничего нет. Попробуйте чуть позже."));
            }
            let n = s.ring.len();
            let mut picked: Vec<usize> = Vec::new();
            for i in 0..n {
                let st = s.ring[i].start;
                let en = if i + 1 < n { s.ring[i + 1].start } else { s.last_start + s.frag_len() };
                if st < to && en > from {
                    picked.push(i);
                }
            }
            if picked.is_empty() {
                bail!(tr!("That part is no longer buffered.",
                    zh: "那一段已不在缓存中。", tw: "那一段已不在快取中。",
                    es: "Esa parte ya no está en el búfer.", fr: "Ce passage n'est plus en mémoire tampon.",
                    ja: "その部分はもうバッファーにありません。", ko: "그 부분은 더 이상 버퍼에 없습니다.", ru: "Этого фрагмента уже нет в буфере."));
            }
            let first = picked[0];
            let last = *picked.last().unwrap();
            let start = s.ring[first].start;
            let end = if last + 1 < n { s.ring[last + 1].start } else { s.last_start + s.frag_len() };
            if let Some(dir) = tmp.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut out = File::create(&tmp)?;
            out.write_all(&s.init)?;
            write_ring(&mut s, first..=last, &mut out)?;
            (start, end)
        };
        let result = ffmpeg::remux_faststart(&tmp, output);
        let _ = std::fs::remove_file(&tmp);
        result?;
        Ok((start, end))
    }

    /// Stop gracefully and finalize the recording file.
    pub fn stop(mut self) -> Result<Finished> {
        let duration = self.now();
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"q");
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                _ if Instant::now() > deadline => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        self.stop_sources();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
        let file_ok = {
            let mut s = self.state.lock();
            s.file = None;
            // The disk buffer's pieces go with their last fragment.
            s.ring.clear();
            s.ring_disk = None;
            s.fragments > 0
        };
        let mut file = None;
        if let (Some(part), Some(fin)) = (self.part_path.take(), self.final_path.take()) {
            if file_ok {
                match finalize(&part, &fin, crate::space::free(part.parent().unwrap_or(&part))) {
                    Ok(true) => {
                        let _ = std::fs::remove_file(&part);
                        file = Some(fin);
                    }
                    other => {
                        // Keep the fragmented file; it is still playable.
                        match other {
                            Err(e) => log::error!("finalize failed, keeping fragmented file: {e:#}"),
                            _ => log::warn!("no room for a second copy, keeping the fragmented file"),
                        }
                        std::fs::rename(&part, &fin)?;
                        file = Some(fin);
                    }
                }
            } else {
                let _ = std::fs::remove_file(&part);
            }
        }
        let duration = file.as_ref().and_then(|f| ffmpeg::probe(f).ok()).map(|p| p.duration).filter(|d| *d > 0.0).unwrap_or(duration);
        Ok(Finished { file, duration })
    }

    /// Show or hide the webcam overlay live (moves it off-frame via an ffmpeg filter command).
    pub fn set_webcam_visible(&mut self, visible: bool) {
        if let Some(stdin) = self.stdin.as_mut() {
            let x = if visible { "W-w-24" } else { "W+10" };
            let _ = stdin.write_all(format!("coverlay@cam -1 x {x}\n").as_bytes());
            let _ = stdin.flush();
        }
    }

    pub fn last_error_lines(&self) -> String {
        self.stderr_tail.lock().iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.reader.is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.stop_sources();
        }
    }
}

impl Recorder {
    /// Stop feeding ffmpeg (it has exited or been told to).
    fn stop_sources(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(v) = self.video.take() {
            v.stop();
        }
        if let Some(a) = self.audio.take() {
            a.stop();
        }
    }
}

/// Webcam in the bottom-right corner at a quarter of the frame height, from input `cam_input`
/// over the picture labelled `[g]`.
fn webcam_overlay(opts: &CaptureOptions, cam_input: u32) -> String {
    let frame_h = opts.size.map(|s| s.1).unwrap_or(1080);
    let cam_h = (frame_h / 4 / 2 * 2).max(120);
    format!("[{cam_input}:v]scale=-2:{cam_h}[cam];[g][cam]overlay@cam=x=W-w-24:y=H-h-24,format=nv12[v]")
}

/// Windows: ffmpeg captures the window or monitor itself (Windows Graphics Capture, a D3D11
/// filter source), so the video needs no input; the webcam is input 1 (DirectShow). Returns the
/// filter graph, ending in `[v]`.
#[cfg(windows)]
fn video_inputs(opts: &CaptureOptions, mode: &str, encoder: &str, cmd: &mut std::process::Command) -> String {
    let mut src = windows::capture_source(&opts.target, mode, opts.border);
    src.push_str(&format!(
        ":max_framerate={fps}:capture_cursor={c}",
        fps = opts.fps,
        c = opts.cursor as u8,
    ));
    if let Some((w, h)) = opts.size {
        src.push_str(&format!(":width={}:height={}:resize_mode={}:scale_mode=bicubic", w / 2 * 2, h / 2 * 2, if opts.stretch { "scale" } else { "scale_aspect" }));
    }
    match &opts.webcam {
        Some(cam) => {
            cmd.args(["-f", "dshow", "-rtbufsize", "64M", "-thread_queue_size", "512", "-i"]).arg(format!("video={cam}"));
            format!("{src},fps={fps},hwdownload,format=bgra[g];{overlay}", fps = opts.fps, overlay = webcam_overlay(opts, 1))
        }
        None => format!("{src},fps={fps}{up}[v]", fps = opts.fps, up = ffmpeg::capture_upload_chain(encoder)),
    }
}

/// macOS: ScreenCaptureKit captures (and scales) the picture and the system sound; the picture
/// reaches ffmpeg as raw NV12 frames on input 1, the webcam (AVFoundation) is input 2. Returns
/// the filter graph, ending in `[v]`, and the running capture.
#[cfg(target_os = "macos")]
fn video_inputs(opts: &CaptureOptions, cmd: &mut std::process::Command, audio: &AudioPipeline, id: &str) -> Result<(String, sck::Capture)> {
    use audio::SystemSource;
    let source = match opts.target {
        Target::Window(h) => sck::Source::Window(h as u32),
        Target::Monitor(h) => sck::Source::Display(h as u32),
    };
    let (w, h) = opts
        .size
        .or_else(|| match opts.target {
            Target::Window(h) => crate::platform::window_size(h),
            Target::Monitor(h) => crate::platform::monitors().into_iter().find(|m| m.handle == h).map(|m| (m.width, m.height)),
        })
        .unwrap_or((1920, 1080));
    let (w, h) = (w / 2 * 2, h / 2 * 2);
    let video = sck::VideoOptions { source, width: w, height: h, fps: opts.fps, cursor: opts.cursor, stretch: opts.stretch, exclude_self: opts.exclude_self };
    let game_pid = match opts.audio.system {
        Some(SystemSource::Process(pid)) => Some(pid),
        _ => None,
    };
    let capture = sck::Capture::start(&video, audio.system_ring().map(|ring| (ring, game_pid)), id)?;
    cmd.args(["-f", "rawvideo", "-pix_fmt", "nv12", "-video_size", &format!("{w}x{h}"), "-framerate", &opts.fps.to_string(), "-thread_queue_size", "64", "-i"])
        .arg(capture.fifo_path());
    // ScreenCaptureKit's 420v frames: BT.709, video range.
    let tag = "setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709";
    let graph = match &opts.webcam {
        Some(cam) => {
            cmd.args(["-f", "avfoundation", "-framerate", "30", "-thread_queue_size", "512", "-i"]).arg(format!("{cam}:none"));
            format!("[1:v]{tag}[g];{}", webcam_overlay(opts, 2))
        }
        None => format!("[1:v]{tag}[v]"),
    };
    Ok((graph, capture))
}

impl State {
    fn frag_len(&self) -> f64 {
        let d = self.last_start - self.prev_start;
        if d > 0.1 && d < 10.0 { d } else { ffmpeg::KEYFRAME_SECS as f64 }
    }
}

/// Append the buffered fragments `range` to `out`.
fn write_ring(s: &mut State, range: std::ops::RangeInclusive<usize>, out: &mut File) -> Result<()> {
    for i in range {
        match &s.ring[i].data {
            RingData::Mem(b) => out.write_all(b)?,
            RingData::Disk { piece, offset, len } => {
                let mut file = &piece.file;
                let mut buf = vec![0u8; *len];
                file.seek(SeekFrom::Start(*offset))?;
                file.read_exact(&mut buf)?;
                file.seek(SeekFrom::End(0))?;
                out.write_all(&buf)?;
            }
        }
    }
    Ok(())
}

/// Create `part` with what is buffered; the reader thread appends from then on.
fn begin_file(s: &mut State, part: &Path) -> Result<()> {
    let mut file = File::create(part).with_context(|| format!("cannot create {}", part.display()))?;
    // Before the first fragment there is no header yet; the reader writes it.
    if !s.init.is_empty() {
        let written = file.write_all(&s.init).map_err(anyhow::Error::from).and_then(|()| match s.ring.len() {
            0 => Ok(()),
            n => write_ring(s, 0..=n - 1, &mut file),
        });
        if let Err(e) = written {
            drop(file);
            let _ = std::fs::remove_file(part);
            return Err(e);
        }
    }
    s.file = Some(file);
    Ok(())
}

fn push_ring(s: &mut State, start: f64, bytes: Vec<u8>) {
    let data = match s.ring_disk.as_mut() {
        Some(disk) => match disk.push(&bytes) {
            Ok(data) => data,
            Err(e) => {
                s.error = Some(format!("{WRITE_FAILED}: buffer: {e}"));
                return;
            }
        },
        None => RingData::Mem(Arc::new(bytes)),
    };
    s.ring.push_back(RingEntry { start, data });
    // Drop history older than the keep window and every pin.
    let oldest_needed = s.pins.iter().map(|(_, t)| *t).fold(start - s.keep_secs, f64::min);
    while s.ring.len() > 1 && s.ring[1].start <= oldest_needed {
        s.ring.pop_front();
    }
}

/// Grab a single frame of a window to an image file.
pub fn screenshot(target: &Target, output: &Path) -> Result<()> {
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    grab_still(target, output).map_err(|e| {
        let err = format!("{e:#}");
        anyhow::anyhow!(tr!("screenshot failed: {err}",
            zh: "截图失败：{err}", tw: "截圖失敗：{err}",
            es: "no se pudo hacer la captura: {err}", fr: "échec de la capture d'écran : {err}",
            ja: "スクリーンショットに失敗しました: {err}", ko: "스크린샷 실패: {err}", ru: "не удалось сделать снимок экрана: {err}"))
    })
}

#[cfg(windows)]
fn grab_still(target: &Target, output: &Path) -> Result<()> {
    let src = windows::capture_source(target, "screenshot", false);
    let out = hidden_command(paths::ffmpeg())
        .args(["-hide_banner", "-loglevel", "warning", "-y", "-filter_complex"])
        .arg(format!("{src}:capture_cursor=0,hwdownload,format=bgra[v]"))
        .args(["-map", "[v]", "-frames:v", "1"])
        .arg(output)
        .stdin(Stdio::null())
        .output()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        bail!("{}", stderr.trim());
    }
    for line in stderr.lines() {
        windows::log_stderr(line);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn grab_still(target: &Target, output: &Path) -> Result<()> {
    match target {
        Target::Window(h) => sck::screenshot(sck::Source::Window(*h as u32), output),
        Target::Monitor(h) => sck::screenshot(sck::Source::Display(*h as u32), output),
    }
}

/// Webcam devices DirectShow exposes.
#[cfg(windows)]
pub fn list_webcams() -> Vec<String> {
    let out = hidden_command(paths::ffmpeg())
        .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .stdin(Stdio::null())
        .output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|l| l.contains("(video)"))
        .filter_map(|l| l.split('"').nth(1).map(str::to_string))
        .collect()
}

/// Cameras AVFoundation exposes (its screen inputs left out).
#[cfg(target_os = "macos")]
pub fn list_webcams() -> Vec<String> {
    let out = hidden_command(paths::ffmpeg())
        .args(["-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""])
        .stdin(Stdio::null())
        .output();
    let Ok(out) = out else { return vec![] };
    parse_avfoundation_cameras(&String::from_utf8_lossy(&out.stderr))
}

/// Names from ffmpeg's AVFoundation device list: "[AVFoundation indev @ 0x..] [0] FaceTime HD Camera".
#[cfg_attr(windows, allow(dead_code))]
fn parse_avfoundation_cameras(list: &str) -> Vec<String> {
    let mut video = false;
    let mut out = Vec::new();
    for line in list.lines() {
        if line.contains("AVFoundation video devices") {
            video = true;
        } else if line.contains("AVFoundation audio devices") {
            video = false;
        } else if video {
            // "[AVFoundation indev @ 0x1] [0] Name": the index follows the first "] [".
            let Some((_, rest)) = line.split_once("] [") else { continue };
            let Some((_, name)) = rest.split_once("] ") else { continue };
            if !name.starts_with("Capture screen") {
                out.push(name.trim().to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fragment every 2 s up to `to`, each holding its own start time as a byte.
    fn feed(s: &mut State, from: u32, to: u32) {
        for t in (from..to).step_by(2) {
            push_ring(s, t as f64, vec![t as u8]);
        }
    }

    #[test]
    fn a_long_fight_keeps_its_first_second_until_it_is_cut() {
        let mut s = State { keep_secs: 35.0, ..Default::default() };
        feed(&mut s, 0, 100);
        // A 111 s fight that began at second 99.
        s.pins.push((1, 99.0));
        feed(&mut s, 100, 212);
        assert!(s.ring[0].start <= 99.0 && s.ring[1].start > 99.0);
        s.pins.clear();
        feed(&mut s, 212, 214);
        assert!(s.ring[0].start >= 212.0 - 37.0, "released: {}", s.ring[0].start);
    }

    #[test]
    fn a_file_begun_mid_capture_holds_the_buffer_first() {
        let path = std::env::temp_dir().join(format!("mgr-begin-{}.part.mp4", uuid::Uuid::new_v4().simple()));
        let mut s = State { keep_secs: 35.0, init: b"init".to_vec(), pins: vec![(1, 0.0)], ..Default::default() };
        feed(&mut s, 0, 200);
        begin_file(&mut s, &path).unwrap();
        s.file = None;
        let got = std::fs::read(&path).unwrap();
        assert_eq!(got.len(), 4 + 100);
        assert_eq!((&got[..4], got[4], got[103]), (&b"init"[..], 0, 198));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disk_buffer_pieces_go_when_nothing_needs_them() {
        let dir = std::env::temp_dir().join(format!("mgr-pieces-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = || std::fs::read_dir(&dir).unwrap().count();
        // Two one-byte fragments per piece, ten seconds kept.
        let mut s = State { keep_secs: 10.0, ring_disk: Some(DiskRing::new(dir.clone(), "t".into(), 2)), ..Default::default() };
        feed(&mut s, 0, 100);
        assert!(files() <= 4, "old pieces are deleted: {}", files());
        // A running cut holds its piece after the buffer has moved past it.
        let RingData::Disk { piece, .. } = &s.ring[0].data else { panic!("on disk") };
        let held = piece.clone();
        let out_path = dir.join("cut.bin");
        let mut out = File::create(&out_path).unwrap();
        let last = s.ring.len() - 1;
        write_ring(&mut s, 0..=last, &mut out).unwrap();
        assert_eq!(std::fs::read(&out_path).unwrap(), (88..100).step_by(2).collect::<Vec<u8>>());
        feed(&mut s, 100, 200);
        assert!(held.path.exists(), "still held");
        let path = held.path.clone();
        drop(held);
        assert!(!path.exists(), "gone on the last release");
        drop(out);
        std::fs::remove_file(out_path).unwrap();
        s.ring.clear();
        s.ring_disk = None;
        assert_eq!(files(), 0);
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn a_recording_with_no_room_for_a_rewrite_stays_fragmented_and_playable() {
        let dir = std::env::temp_dir().join(format!("mgr-finalize-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let (part, fin) = (dir.join("m.part.mp4"), dir.join("m.mp4"));
        let made = hidden_command(paths::ffmpeg())
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=30:duration=2", "-pix_fmt", "yuv420p", "-movflags", "frag_keyframe+empty_moov+default_base_moof"])
            .arg(&part)
            .status()
            .unwrap();
        assert!(made.success());
        let size = std::fs::metadata(&part).unwrap().len();
        assert!(!finalize(&part, &fin, Some(size + crate::space::FLOOR - 1)).unwrap());
        assert!(!fin.exists(), "nothing was written");
        // A failed rewrite takes its partial output with it.
        let broken = dir.join("broken.part.mp4");
        std::fs::write(&broken, b"not a video").unwrap();
        std::fs::write(&fin, b"half written").unwrap();
        assert!(finalize(&broken, &fin, None).is_err());
        assert!(!fin.exists() && broken.exists());
        // What `stop` then does.
        std::fs::rename(&part, &fin).unwrap();
        let probe = ffmpeg::probe(&fin).unwrap();
        assert!((probe.duration - 2.0).abs() < 0.2, "{}", probe.duration);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn avfoundation_camera_names() {
        let list = "[AVFoundation indev @ 0x1] AVFoundation video devices:\n\
            [AVFoundation indev @ 0x1] [0] FaceTime HD Camera\n\
            [AVFoundation indev @ 0x1] [1] Capture screen 0\n\
            [AVFoundation indev @ 0x1] [2] Cam [Studio] 4K\n\
            [AVFoundation indev @ 0x1] AVFoundation audio devices:\n\
            [AVFoundation indev @ 0x1] [0] MacBook Pro Microphone\n";
        assert_eq!(super::parse_avfoundation_cameras(list), vec!["FaceTime HD Camera", "Cam [Studio] 4K"]);
    }
}
