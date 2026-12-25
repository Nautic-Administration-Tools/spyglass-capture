//! Runs the resident with fake services and hidden windows, and lets things go wrong. Each case is
//! a process of its own, because a program can have one event loop only.
use anyhow::Result;
use spyglass_core::{
    inbox::Inbox,
    paths::{Paths, Places},
    settings::Settings,
    Rect,
};
use spyglass_platform::{CaptureOptions, Frame, Monitor, ScreenCapture};
use spyglass_resident::app::{self, Rehearsal};
use spyglass_ui_model::{
    backend::{NativeWindows, Services},
    commands::CommandId,
    fakes::{self, FakeScreen},
};
use std::{
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::Duration,
};

const CASE: &str = "SPYGLASS_TEST_CASE";
const FOLDER: &str = "SPYGLASS_TEST_FOLDER";

/// Panics while the panel is drawn, on the thread of the windows.
struct Bad {
    times: AtomicU32,
}

impl NativeWindows for Bad {
    fn make_tool_window(&self, _: isize, _: bool) -> Result<()> {
        Ok(())
    }
    fn set_opacity(&self, _: isize, _: f32) -> Result<()> {
        Ok(())
    }
    fn work_area(&self, monitor: &Monitor) -> Result<Rect> {
        let left = self.times.load(Ordering::Relaxed);
        if left > 0 {
            self.times.store(left - 1, Ordering::Relaxed);
            panic!("a private {}", "window title");
        }
        Ok(monitor.area)
    }
}

/// Another desk as soon as the overlay is there, or a locked screen.
struct Undocked {
    screen: FakeScreen,
    asked: AtomicU32,
    locks: bool,
}

impl ScreenCapture for Undocked {
    fn is_locked(&self) -> bool {
        self.locks
    }
    fn monitors(&self) -> Result<Vec<Monitor>> {
        let mut monitors = self.screen.monitors.clone();
        if self.asked.fetch_add(1, Ordering::Relaxed) >= 2 && !self.locks {
            monitors.truncate(1);
        }
        Ok(monitors)
    }
    fn capture_desktop(&self, _: CaptureOptions) -> Result<Frame> {
        Ok(self.screen.frame.clone())
    }
}

fn paths(folder: &Path) -> Paths {
    let places = Places {
        forced_data: Some(folder.join("data")),
        forced_captures: Some(folder.join("captures")),
        ..Places::default()
    };
    Paths::choose(&places).unwrap()
}

fn child(case: &str, folder: &Path) -> Result<()> {
    let paths = paths(folder);
    Settings::default().save(&paths.settings_file())?;
    let times = match case {
        "once" => 1,
        "always" => 1_000,
        _ => 0,
    };
    let mut services = Services {
        native: Some(Arc::new(Bad {
            times: AtomicU32::new(times),
        })),
        ..fakes::services()
    };
    if case == "undocked" || case == "locked" {
        services.capture = Arc::new(Undocked {
            screen: FakeScreen::default(),
            asked: AtomicU32::new(0),
            locks: case == "locked",
        });
    }
    let rehearsal = Rehearsal {
        ends_after: Duration::from_secs(6),
        captures_at: Some(Duration::from_millis(500)),
        captures_left: if case == "once" { 2 } else { 1 },
        command: CommandId::CaptureRegion,
        shows: false,
        keeps: true,
    };
    app::run(paths, None, services, Some(rehearsal))
}

fn main() {
    if let (Ok(case), Some(folder)) = (std::env::var(CASE), std::env::var_os(FOLDER)) {
        let result = child(&case, Path::new(&folder));
        std::process::exit(i32::from(result.is_err()));
    }
    for (case, captures, works, line) in [
        ("once", 2, true, "PANIC at"),
        ("always", 1, false, "PANIC at"),
        ("undocked", 0, true, "The screens changed"),
        ("locked", 0, true, "The overlay lost"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .env(CASE, case)
            .env(FOLDER, folder.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), works, "{case}: {said}");
        let notes = Inbox::new(paths(folder.path()).inbox()).waiting();
        assert_eq!(notes.len(), captures, "{case}: a capture is lost. {said}");
        assert!(notes.iter().all(|(_, n)| n.path.exists()));
        let log = std::fs::read_to_string(paths(folder.path()).logs().join("spyglass.log"));
        let log = log.unwrap();
        assert!(log.contains(line), "{log}");
        assert!(case != "once" || log.contains("Screen (x"), "{log}");
        assert!(!log.contains("private"), "{log}");
        println!("test {case} ... ok");
    }
}
