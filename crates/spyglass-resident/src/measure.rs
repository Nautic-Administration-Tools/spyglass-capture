//! `SPYGLASS_MEASURE=seconds`: runs the resident with fake services and hidden windows, so that
//! memory and processor time can be read from outside. It registers no keys, reads no screen and
//! leaves the clipboard alone. It captures five times, from halfway on.
//!
//! `SPYGLASS_MEASURE_SERVICES=real` uses the real screen, window list and window styles. The
//! picture stays in memory and is dropped at once. `small` shows a small overlay with a fake
//! picture five times, to time how long Windows needs to show it. `delay` does so once, after the
//! countdown.
use crate::{
    app::{self, Rehearsal},
    backend,
};
use anyhow::{bail, Context, Result};
use spyglass_core::{
    paths::{Paths, Places},
    settings::Settings,
    Bitmap, Rect,
};
use spyglass_platform::{CaptureOptions, Frame, Monitor, ScreenCapture};
use spyglass_ui_model::{backend::Services, commands::CommandId, fakes};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// Makes its picture during the capture, as a real screen does, so nothing of it is idle memory.
struct Generated(Rect);

const LARGE: Rect = Rect::new(0, 0, 2880, 1800);
const SMALL: Rect = Rect::new(60, 60, 420, 260);

impl ScreenCapture for Generated {
    fn monitors(&self) -> Result<Vec<Monitor>> {
        Ok(vec![Monitor {
            id: "measure".into(),
            area: self.0,
            scale: 1.25,
            primary: true,
        }])
    }
    fn capture_desktop(&self, _options: CaptureOptions) -> Result<Frame> {
        let area = self.0;
        let mut image = Bitmap::new(area.width, area.height);
        for (i, p) in image
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            p.copy_from_slice(&[(i / 97) as u8, (i / 1009) as u8, 120, 255]);
        }
        Ok(Frame { image, area })
    }
}

pub fn run(seconds: &str) -> Result<()> {
    let seconds: u64 = seconds
        .parse()
        .context("SPYGLASS_MEASURE is a number of seconds")?;
    let folder = std::env::var_os("SPYGLASS_DATA_DIR").map(PathBuf::from);
    let folder = folder.context("Set SPYGLASS_DATA_DIR to a folder for this measurement")?;
    let paths = Paths::choose(&Places {
        forced_data: Some(folder),
        ..Places::default()
    })?;
    let settings = Settings {
        capture_folder: Some(paths.data().join("captures")),
        ..Settings::default()
    };
    settings.save(&paths.settings_file())?;

    // The real hotkey thread runs, but `Hotkeys::register` is never called.
    let idle_keys = spyglass_platform::hotkeys(|| ())?;
    let kind = std::env::var("SPYGLASS_MEASURE_SERVICES").unwrap_or_default();
    let fake = |area| Services {
        capture: Arc::new(Generated(area)),
        ..fakes::services()
    };
    let services = match kind.as_str() {
        "" => fake(LARGE),
        "small" | "delay" => Services {
            native: backend::system().native,
            ..fake(SMALL)
        },
        "real" => Services {
            clipboard: fakes::services().clipboard,
            hotkeys: None,
            snipping_key: None,
            ..backend::system()
        },
        _ => bail!("SPYGLASS_MEASURE_SERVICES is real, small or delay"),
    };
    let rehearsal = Rehearsal {
        ends_after: Duration::from_secs(seconds),
        captures_at: Some(Duration::from_secs(seconds) / 2),
        captures_left: if kind == "delay" { 1 } else { 5 },
        command: match kind.as_str() {
            "delay" => CommandId::CaptureDelayed,
            _ => CommandId::CaptureRegion,
        },
        shows: matches!(kind.as_str(), "small" | "delay"),
        keeps: kind != "real",
    };
    app::run(paths, None, services, Some(rehearsal))?;
    drop(idle_keys);
    Ok(())
}
