use super::Target;
use crate::{paths, platform::hidden_command};
use anyhow::{bail, Context, Result};
use parking_lot::{Condvar, Mutex};
use std::process::Stdio;
use std::sync::Once;
use std::time::Duration;
use windows_version::OsVersion;

// GraphicsCaptureSession.IsBorderRequired was introduced in Windows build 20348.
const BORDERLESS_MIN_BUILD: u32 = 20_348;
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
const FIRST_CAPTURE_WAIT: Duration = Duration::from_millis(1_500);

static PROBE_STARTED: Once = Once::new();
static PROBE_READY: Condvar = Condvar::new();
static FFMPEG_CAPABILITIES: Mutex<Option<FfmpegCapabilities>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DisplayBorder {
    Available,
    Missing,
    FilterMissing,
    Unknown,
}

impl DisplayBorder {
    fn label(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Missing => "missing",
            Self::FilterMissing => "missing (gfxcapture filter unavailable)",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone)]
struct FfmpegCapabilities {
    version: Option<String>,
    display_border: DisplayBorder,
}

pub(super) fn prepare() {
    PROBE_STARTED.call_once(|| {
        tauri::async_runtime::spawn(async {
            let capabilities = probe_capabilities().await.unwrap_or_else(|error| {
                log::warn!("FFmpeg gfxcapture probe failed: {error:#}");
                FfmpegCapabilities {
                    version: None,
                    display_border: DisplayBorder::Unknown,
                }
            });
            *FFMPEG_CAPABILITIES.lock() = Some(capabilities);
            PROBE_READY.notify_all();
        });
    });
}

async fn probe_capabilities() -> Result<FfmpegCapabilities> {
    let mut command = tokio::process::Command::from(hidden_command(paths::ffmpeg()));
    // Keep FFmpeg's banner to read its version from the same probe as the filter help.
    let output = tokio::time::timeout(
        PROBE_TIMEOUT,
        command
            .args(["-h", "filter=gfxcapture"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("timed out")??;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let display_border = parse_display_border(&text);
    if !output.status.success() && display_border != DisplayBorder::FilterMissing {
        bail!("{}", output.status);
    }
    let version = text
        .lines()
        .find_map(|line| {
            line.strip_prefix("ffmpeg version ")?
                .split_whitespace()
                .next()
        })
        .map(str::to_owned);
    Ok(FfmpegCapabilities {
        version,
        display_border,
    })
}

fn parse_display_border(help: &str) -> DisplayBorder {
    if help.lines().any(|line| line.trim() == "Filter gfxcapture") {
        if help
            .lines()
            .any(|line| line.split_whitespace().next() == Some("display_border"))
        {
            DisplayBorder::Available
        } else {
            DisplayBorder::Missing
        }
    } else if help.contains("Unknown filter 'gfxcapture'") {
        DisplayBorder::FilterMissing
    } else {
        DisplayBorder::Unknown
    }
}

fn border_option(build: u32, support: DisplayBorder, requested: bool) -> Option<u8> {
    (support == DisplayBorder::Available)
        .then_some(u8::from(requested || build < BORDERLESS_MIN_BUILD))
}

pub(super) fn capture_source(target: &Target, mode: &str, border_requested: bool) -> String {
    prepare();
    let capabilities = {
        let mut capabilities = FFMPEG_CAPABILITIES.lock();
        // Startup prewarms this probe. Wait briefly if a capture arrives before it finishes.
        PROBE_READY.wait_while_for(
            &mut capabilities,
            |state| state.is_none(),
            FIRST_CAPTURE_WAIT,
        );
        capabilities.clone()
    };
    let version = capabilities
        .as_ref()
        .and_then(|info| info.version.as_deref())
        .unwrap_or("unknown");
    let support = capabilities
        .as_ref()
        .map_or(DisplayBorder::Unknown, |info| info.display_border);
    let build = OsVersion::current().build;
    let (kind, handle_option, handle) = match *target {
        Target::Window(handle) => ("window", "hwnd", handle),
        Target::Monitor(handle) => ("monitor", "hmonitor", handle),
    };
    let border = border_option(build, support, border_requested);
    let border_value = match border {
        Some(1) => "1",
        Some(_) => "0",
        None => "omitted",
    };
    log::info!(
        "Windows capture: recorder_version={} windows_build={build} ffmpeg_path={} ffmpeg_version={version} \
         backend=gfxcapture target={kind} {handle_option}={handle} mode={mode} \
         border_requested={} display_border_support={} display_border={border_value}",
        env!("CARGO_PKG_VERSION"),
        paths::ffmpeg().display(),
        u8::from(border_requested),
        support.label(),
    );
    if build > 0 && build < BORDERLESS_MIN_BUILD {
        log::info!("Windows build {build} requires the Windows Graphics Capture indicator.");
    } else if border == Some(0) {
        log::info!("Windows controls borderless capture. A denied request or another capture session can keep the indicator visible.");
    }
    if border.is_none() {
        log::info!("The display_border option was omitted. FFmpeg defaults and Windows capture rules apply.");
    }

    let mut source = format!("gfxcapture={handle_option}={handle}");
    if let Some(border) = border {
        source.push_str(&format!(":display_border={border}"));
    }
    source
}

pub(super) fn log_stderr(line: &str) {
    if line.contains("gfxcapture")
        || line.contains("display_border")
        || line.contains("border drawing")
    {
        log::warn!("ffmpeg: {line}");
    } else {
        log::debug!("ffmpeg: {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_requires_indicator_below_build_20348() {
        for build in [19_045, 20_347] {
            assert_eq!(
                border_option(build, DisplayBorder::Available, false),
                Some(1)
            );
        }
    }

    #[test]
    fn policy_applies_requested_preference_from_build_20348() {
        for build in [20_348, 22_000, 26_200] {
            assert_eq!(
                border_option(build, DisplayBorder::Available, false),
                Some(0)
            );
            assert_eq!(
                border_option(build, DisplayBorder::Available, true),
                Some(1)
            );
        }
    }

    #[test]
    fn policy_omits_an_unverified_or_unavailable_option() {
        for support in [
            DisplayBorder::Missing,
            DisplayBorder::FilterMissing,
            DisplayBorder::Unknown,
        ] {
            assert_eq!(border_option(19_045, support, false), None);
            assert_eq!(border_option(26_200, support, true), None);
        }
    }

    #[test]
    fn probe_distinguishes_help_missing_option_missing_filter_and_unknown() {
        assert_eq!(
            parse_display_border(
                "Filter gfxcapture\r\ngfxcapture AVOptions:\r\n   display_border <boolean>\r\n"
            ),
            DisplayBorder::Available
        );
        assert_eq!(
            parse_display_border(
                "Filter gfxcapture\n   capture_border <boolean>\n   capture_cursor <boolean>\n"
            ),
            DisplayBorder::Missing
        );
        assert_eq!(
            parse_display_border("Unknown filter 'gfxcapture'.\n"),
            DisplayBorder::FilterMissing
        );
        assert_eq!(
            parse_display_border("Some wrapper output"),
            DisplayBorder::Unknown
        );
    }
}
