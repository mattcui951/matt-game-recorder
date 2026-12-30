//! Manual smoke test: records the primary monitor for N seconds to a full file and a RAM ring,
//! then cuts a clip from the ring.  `cargo run --example capture_test -- <out_dir> [secs]`
//!
//! Windows: `cargo run --example capture_test -- <new_out_dir> 10 --fixture` records an
//! owned FFplay test pattern with silent audio, then checks the saved file and its exports.
//! Put ffplay.exe alongside the bundled FFmpeg tools before running the fixture.

use mgr_lib::capture::{audio::{AudioConfig, SystemSource}, CaptureOptions, Recorder, RingOptions, Target};
use std::path::PathBuf;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--fixture") {
        #[cfg(windows)]
        {
            let [_, out, secs, flag] = args.as_slice() else {
                anyhow::bail!("usage: capture_test <new_out_dir> <secs> --fixture");
            };
            anyhow::ensure!(flag == "--fixture", "--fixture must follow the duration");
            return fixture::run(&PathBuf::from(out), secs.parse()?);
        }
        #[cfg(not(windows))]
        anyhow::bail!("--fixture requires Windows");
    }
    let out = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| ".".into()));
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    std::fs::create_dir_all(&out)?;
    let mon = mgr_lib::platform::monitors().into_iter().find(|m| m.primary).expect("monitor");
    println!("monitor {:?}", mon);
    println!("encoders: {:?}", mgr_lib::ffmpeg::encoders().iter().filter(|e| e.available).map(|e| &e.id).collect::<Vec<_>>());
    let rec = Recorder::start(CaptureOptions {
        target: Target::Monitor(mon.handle),
        fps: 60,
        size: Some((1080 * mon.width / mon.height / 2 * 2, 1080)),
        stretch: false,
        cursor: true,
        border: false,
        exclude_self: true,
        encoder: mgr_lib::ffmpeg::best_encoder(""),
        encoder_preset: "default".into(),
        bitrate_kbps: 8000,
        audio: AudioConfig { system: Some(SystemSource::Device("default".into())), system_gain: 1.0, mic: Some("default".into()), mic_gain: 1.0, mic_mono: false },
        webcam: None,
        file: Some(out.join("full.mp4")),
        ring: Some(RingOptions { in_ram: true, temp_dir: out.clone(), keep_secs: 30.0 }),
    })?;
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        std::thread::sleep(Duration::from_millis(500));
        print!("now={:.2} ", rec.now());
    }
    println!();
    let (a, b) = rec.extract(2.0, 5.0, &out.join("clip.mp4"))?;
    println!("clip covers {a:.2}..{b:.2}");
    let fin = rec.stop()?;
    println!("finished: {:?} dur={:.2}", fin.file, fin.duration);
    Ok(())
}

#[cfg(windows)]
mod fixture {
    use anyhow::{bail, ensure, Context, Result};
    use mgr_lib::capture::{audio::AudioConfig, CaptureOptions, Recorder, RingOptions, Target};
    use mgr_lib::{
        ffmpeg::{self, RenderSpec, Segment},
        paths, platform,
    };
    use std::ops::RangeInclusive;
    use std::path::Path;
    use std::process::{Child, Stdio};
    use std::sync::atomic::AtomicBool;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const FRAME_SIZE: (u32, u32) = (960, 540);
    const VERTICAL_SIZE: (u32, u32) = (360, 640);

    struct FixtureWindow(Child);

    impl Drop for FixtureWindow {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl FixtureWindow {
        fn open(secs: u64) -> Result<(Self, isize)> {
            let ffplay = paths::ffmpeg().with_file_name("ffplay.exe");
            let mut player = Self(
                platform::hidden_command(&ffplay)
                    .args([
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-autoexit",
                        "-an",
                        "-noborder",
                        "-window_title",
                        "MGR Capture Fixture",
                        "-t",
                        &(secs + 15).to_string(),
                        "-f",
                        "lavfi",
                        "-i",
                        "testsrc2=s=960x540:r=60,drawbox=x=0:y=0:w=iw:h=ih:color=blue:t=20",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .spawn()
                    .with_context(|| format!("starting {}", ffplay.display()))?,
            );
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                if let Some(status) = player.0.try_wait()? {
                    bail!("fixture window exited with {status}");
                }
                if let Some(hwnd) = platform::main_window_of(player.0.id(), None) {
                    if platform::window_size(hwnd).is_some_and(|(w, h)| w >= 320 && h >= 180) {
                        return Ok((player, hwnd));
                    }
                }
                sleep(Duration::from_millis(50));
            }
            bail!("fixture window did not become ready");
        }
    }

    /// A full-match file begun during capture holds the buffered footage first; a dropped one
    /// leaves nothing behind.
    fn check_late_file(mut options: CaptureOptions, out: &Path, codec: &str) -> Result<()> {
        options.file = None;
        let late = out.join("late.mp4");
        let mut recorder = Recorder::start(options)?;
        recorder.pin(0.0);
        sleep(Duration::from_secs(5));
        recorder.start_file(out.join("dropped.mp4"))?;
        sleep(Duration::from_secs(1));
        recorder.drop_file();
        ensure!(!out.join("dropped.part.mp4").exists(), "dropped file is still there");
        recorder.start_file(late.clone())?;
        sleep(Duration::from_secs(3));
        ensure!(recorder.buffered_from() == 0.0, "pinned buffer lost its start");
        let finished = recorder.stop()?;
        ensure!(finished.file.as_deref() == Some(late.as_path()), "late file was not finalized");
        ensure!(!out.join("dropped.mp4").exists(), "dropped file was finalized");
        check_mp4(&late, FRAME_SIZE, codec, 7.0..=10.0)
    }

    fn check_mp4(
        file: &Path,
        size: (u32, u32),
        codec: &str,
        duration: RangeInclusive<f64>,
    ) -> Result<()> {
        let output = platform::hidden_command(paths::ffprobe())
            .args(["-v", "error", "-count_frames", "-show_entries",
                "stream=codec_type,codec_name,width,height,start_time,duration,nb_read_frames:format=duration",
                "-of", "json"])
            .arg(file)
            .output()?;
        ensure!(
            output.status.success() && output.stderr.is_empty(),
            "{} cannot be decoded: {}",
            file.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        let data: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let streams = data["streams"].as_array().context("missing streams")?;
        ensure!(
            streams.len() == 2,
            "{}: expected video and AAC audio",
            file.display()
        );
        let number = |value: &serde_json::Value| -> f64 {
            value
                .as_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or(f64::NAN)
        };
        let video = &streams[0];
        let audio = &streams[1];
        ensure!(
            video["codec_type"] == "video"
                && video["codec_name"] == codec
                && video["width"].as_u64() == Some(size.0.into())
                && video["height"].as_u64() == Some(size.1.into())
                && audio["codec_type"] == "audio"
                && audio["codec_name"] == "aac",
            "{} has unexpected streams: {streams:?}",
            file.display()
        );
        for stream in streams {
            ensure!(
                number(&stream["nb_read_frames"]) > 0.0
                    && number(&stream["start_time"]).abs() <= 0.20
                    && duration.contains(&number(&stream["duration"])),
                "{} has invalid stream timing: {stream}",
                file.display()
            );
        }
        let mp4_duration = number(&data["format"]["duration"]);
        ensure!(
            duration.contains(&mp4_duration),
            "{} duration {mp4_duration:.3} outside {duration:?}",
            file.display()
        );
        println!("{}: {}x{} {codec}/AAC, {mp4_duration:.3}s, video starts at {:.3}s, audio starts at {:.3}s",
            file.display(), size.0, size.1, number(&video["start_time"]), number(&audio["start_time"]));
        Ok(())
    }

    pub fn run(out: &Path, secs: u64) -> Result<()> {
        ensure!(
            (8..=30).contains(&secs),
            "fixture must run for 8 to 30 seconds"
        );
        std::fs::create_dir(out).with_context(|| format!("creating {}", out.display()))?;
        let encoder = ffmpeg::encoders()
            .iter()
            .find(|e| e.available && (e.id.starts_with("av1_") || e.id.starts_with("hevc_")))
            .context("fixture needs an AV1 or HEVC GPU encoder to exercise transcoding")?;
        let codec = encoder
            .id
            .split('_')
            .next()
            .context("missing encoder codec")?;
        let h264 = ffmpeg::encoders()
            .iter()
            .find(|e| e.available && e.id.starts_with("h264_"))
            .context("fixture needs an H.264 GPU encoder")?;
        let full = out.join("full.mp4");
        let clip = out.join("clip.mp4");
        let (fixture, hwnd) = FixtureWindow::open(secs)?;
        let options = CaptureOptions {
            target: Target::Window(hwnd),
            fps: 60,
            size: Some(FRAME_SIZE),
            stretch: false,
            cursor: false,
            border: false,
            exclude_self: true,
            encoder: encoder.id.clone(),
            encoder_preset: "default".into(),
            bitrate_kbps: 8000,
            audio: AudioConfig {
                system: None,
                system_gain: 0.0,
                mic: None,
                mic_gain: 0.0,
                mic_mono: false,
            },
            webcam: None,
            file: Some(full.clone()),
            ring: Some(RingOptions {
                in_ram: true,
                temp_dir: out.into(),
                keep_secs: 30.0,
            }),
        };
        let mut recorder = Recorder::start(options.clone())?;
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            sleep(Duration::from_millis(200));
            if let Some(error) = recorder.failure() {
                bail!("fixture recorder failed: {error}");
            }
        }
        let (start, end) = recorder.extract(2.0, 5.0, &clip)?;
        ensure!(
            start <= 2.0 && end >= 5.0,
            "ring clip only covers {start:.3}..{end:.3}"
        );
        let finished = recorder.stop()?;
        check_late_file(options, out, codec)?;
        drop(fixture);
        ensure!(
            finished.file.as_deref() == Some(full.as_path()),
            "recording was not finalized"
        );
        check_mp4(
            &full,
            FRAME_SIZE,
            codec,
            (secs as f64 - 3.0)..=(secs as f64 + 1.0),
        )?;
        check_mp4(
            &clip,
            FRAME_SIZE,
            codec,
            (end - start - 0.2)..=(end - start + 0.2),
        )?;

        // Capture starts a new GOP every two seconds. One second is within the first GOP.
        let trim = out.join("trim.mp4");
        ffmpeg::cut_shareable(&full, 1.0, 4.0, &trim, &h264.id, 8000)?;
        let vertical = out.join("export_9x16.mp4");
        ffmpeg::render(
            &RenderSpec {
                segments: vec![Segment {
                    file: full,
                    start: 1.0,
                    end: 4.0,
                    volume: 100.0,
                    crop: "fill".into(),
                }],
                width: VERTICAL_SIZE.0,
                height: VERTICAL_SIZE.1,
                fps: 60,
                encoder: h264.id.clone(),
                bitrate_kbps: 8000,
                master_volume: 100.0,
                watermark: false,
                output: vertical.clone(),
            },
            &AtomicBool::new(false),
            |_| {},
        )?;
        check_mp4(&vertical, VERTICAL_SIZE, "h264", 2.85..=3.15)?;
        check_mp4(&trim, FRAME_SIZE, "h264", 2.85..=3.15)?;
        Ok(())
    }
}
