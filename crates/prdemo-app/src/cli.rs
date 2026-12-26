//! CLI arguments for desktop launch, `.PRdemo` file association, and scripted UI screenshots.

use std::path::PathBuf;

use crate::safe_insets::SafeInsets;

#[derive(Debug, Default, Clone)]
pub struct LaunchArgs {
    /// Local path or HTTP(S) URL of a `.PRdemo` replay to open on startup.
    pub demo: Option<String>,
    /// Optional user directory overriding bundled/packed minimaps.
    pub maps_dir: Option<PathBuf>,
    /// Optional initial tick to seek to after loading.
    pub initial_tick: Option<usize>,
    /// Optional initial countdown time string (`H:MM:SS`, matching `?t=`).
    pub initial_time_hms: Option<String>,
    /// Optional initial camera center & zoom (`?cx=&cy=&czoom=`).
    pub initial_cx: Option<f32>,
    pub initial_cy: Option<f32>,
    pub initial_czoom: Option<f32>,
    /// Optional window size (`WxH`) for scripted verification.
    pub window: Option<[f32; 2]>,
    /// Optional simulated `SafeInsets` (`top,bottom`).
    pub safe_insets: Option<SafeInsets>,
    /// Optional mobile sheet tab to open on startup (for scripted inspection).
    pub open_sheet_tab: Option<String>,
    /// Optional PNG screenshot output path (requires `shots` feature).
    pub screenshot: Option<PathBuf>,
}

pub const USAGE: &str = "Usage: realitytracker [demo.PRdemo] [--demo <path|url>] [--maps-dir <dir>] [--tick <N>] [--window <WxH>] [--safe-insets <T,B>] [--screenshot <file.png>]";

pub fn parse<I: IntoIterator<Item = String>>(iter: I) -> Result<LaunchArgs, String> {
    let mut out = LaunchArgs::default();
    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => {
                out.demo = Some(args.next().ok_or("--demo requires a path or URL")?);
            }
            "--maps-dir" => {
                out.maps_dir = Some(PathBuf::from(
                    args.next().ok_or("--maps-dir requires a directory")?,
                ));
            }
            "--tick" => {
                let s = args.next().ok_or("--tick requires an integer")?;
                out.initial_tick = Some(s.parse().map_err(|e| format!("invalid --tick: {e}"))?);
            }
            "--window" => {
                let s = args.next().ok_or("--window requires WxH")?;
                let (w, h) = s
                    .split_once('x')
                    .or_else(|| s.split_once('X'))
                    .ok_or("--window must be formatted WxH")?;
                let w: f32 = w.parse().map_err(|e| format!("invalid width: {e}"))?;
                let h: f32 = h.parse().map_err(|e| format!("invalid height: {e}"))?;
                out.window = Some([w, h]);
            }
            "--safe-insets" => {
                let s = args.next().ok_or("--safe-insets requires top,bottom")?;
                let (t, b) = s
                    .split_once(',')
                    .ok_or("--safe-insets must be formatted top,bottom")?;
                let top: f32 = t.parse().map_err(|e| format!("invalid top inset: {e}"))?;
                let bottom: f32 = b
                    .parse()
                    .map_err(|e| format!("invalid bottom inset: {e}"))?;
                out.safe_insets = Some(SafeInsets::new(top, 0.0, bottom, 0.0));
            }
            "--open-tab" => {
                out.open_sheet_tab = Some(args.next().ok_or("--open-tab requires a tab name")?);
            }
            "--screenshot" => {
                out.screenshot = Some(PathBuf::from(
                    args.next().ok_or("--screenshot requires a file path")?,
                ));
            }
            "-h" | "--help" => return Err(USAGE.to_owned()),
            other if !other.starts_with('-') && out.demo.is_none() => {
                out.demo = Some(other.to_owned());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(out)
}
