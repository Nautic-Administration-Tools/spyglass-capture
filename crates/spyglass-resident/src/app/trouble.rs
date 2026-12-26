//! What the resident does when something goes wrong: a panic must not cost a capture, and a studio
//! that fails must not fail silently.
use super::{way_out::Leave, App};
use spyglass_core::log;
use spyglass_ui_model::flow::Event;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    process::Child,
    time::{Duration, Instant},
};
use winit::event_loop::ActiveEventLoop;

/// Two panics this close together mean that going on makes no sense.
const SOON: Duration = Duration::from_secs(10);
/// A studio that ends sooner never showed a window that the user could work in.
const START: Duration = Duration::from_secs(15);
/// While the overlay is open. Windows tells only the window procedure of the toolkit.
const LOOK_AT_SCREENS: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Trouble {
    last_panic: Option<Instant>,
    /// The program must end. The event loop may still deliver a few events.
    pub over: bool,
    screens_seen: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Fine,
    GoOn,
    GiveUp,
}

impl Trouble {
    fn judge(&mut self, panicked: bool, now: Instant) -> Verdict {
        if !panicked {
            return Verdict::Fine;
        }
        let last = self.last_panic.replace(now);
        match last.is_some_and(|last| now.duration_since(last) < SOON) {
            true => Verdict::GiveUp,
            false => Verdict::GoOn,
        }
    }
}

impl App {
    /// Runs one event. A panic closes the windows, but the work in the background goes on, so a
    /// capture that is being saved still reaches the disk.
    pub(super) fn guarded(&mut self, event_loop: &ActiveEventLoop, work: impl FnOnce(&mut Self)) {
        if self.trouble.over {
            return;
        }
        let done = catch_unwind(AssertUnwindSafe(|| work(self)));
        match self.trouble.judge(done.is_err(), Instant::now()) {
            Verdict::Fine => {}
            Verdict::GoOn => {
                self.close_windows();
                self.session.handle(Event::Cancelled);
                self.session.flow.notice(
                    "Something went wrong",
                    "Captures that were taken before are safe. Press the capture key to try again."
                        .into(),
                );
                self.panel_is_stale = true;
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
            }
            Verdict::GiveUp => {
                self.close_windows();
                self.trouble.over = true;
                event_loop.exit();
            }
        }
    }

    /// Their contents may be half finished.
    pub(super) fn close_windows(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.screens.clear();
            self.overlay = None;
            self.way_out = None;
            self.next_screens = Default::default();
            self.next_fonts = None;
            self.panel = None;
            self.countdown = None;
            self.video_setup = None;
            self.recording = None;
            self.audio_bar = None;
            self.hurry = None;
        }));
    }

    /// The frozen picture fits only the monitors it was taken from. Returns when to look again.
    pub(super) fn watch_screens(&mut self, event_loop: &ActiveEventLoop) -> Option<Duration> {
        let Some(overlay) = &self.overlay else {
            self.trouble.screens_seen = None;
            return None;
        };
        let passed = self.trouble.screens_seen.map(|t| t.elapsed());
        if let Some(left) = passed.and_then(|p| LOOK_AT_SCREENS.checked_sub(p)) {
            return Some(left);
        }
        self.trouble.screens_seen = Some(Instant::now());
        // A failure says nothing about the monitors.
        let same = |now: Vec<_>| now == overlay.monitors();
        if self.capture.monitors().map_or(true, same) {
            return Some(LOOK_AT_SCREENS);
        }
        log::note("The screens changed while the overlay was open", &[]);
        self.give_up(
            event_loop,
            "Your screens changed",
            "Nothing was captured. Press the capture key to try again.",
        );
        None
    }

    /// Closes the overlay without a capture and says why.
    pub(super) fn give_up(&mut self, event_loop: &ActiveEventLoop, title: &str, body: &str) {
        let tasks = self.session.handle(Event::Cancelled);
        self.perform(event_loop, tasks);
        self.session.flow.notice(title, body.into());
    }

    /// Closes the overlay when the user cannot, or does not want to. Returns when to look again.
    pub(super) fn watch_way_out(&mut self, event_loop: &ActiveEventLoop) -> Option<Duration> {
        let way = self.way_out.as_mut()?;
        let keyboard = self.screens.iter().any(|s| s.window.has_focus());
        match way.look(keyboard, self.capture.is_locked(), Instant::now()) {
            Ok(wait) => return Some(wait),
            Err(Leave::Quietly) => {
                log::note("The overlay lost the keyboard or the screen", &[]);
                let tasks = self.session.handle(Event::Cancelled);
                self.perform(event_loop, tasks);
            }
            Err(Leave::NeverHeard) => {
                log::note("The overlay never got the keyboard", &[]);
                self.give_up(
                    event_loop,
                    "The capture was closed",
                    "Another program kept the keyboard. Press the capture key to try again.",
                );
            }
        }
        None
    }
}

/// Waits for the studio on a small thread, which ends with it.
pub(super) fn watch_studio(mut studio: Child, failed: impl FnOnce(Duration) + Send + 'static) {
    let started = Instant::now();
    let watch = move || {
        if let Ok(status) = studio.wait() {
            if !status.success() {
                let code = status.code().unwrap_or_default();
                log::note("The studio ended with code", &[code.into()]);
                failed(started.elapsed());
            }
        }
    };
    let thread = std::thread::Builder::new().stack_size(64 * 1024);
    if let Err(e) = thread.spawn(watch) {
        log::failed("Watching the studio", e);
    }
}

/// Title and text for a studio that ended with an error after this time.
pub(super) fn studio_message(lived: Duration) -> (&'static str, &'static str) {
    match lived < START {
        true => (
            "The window could not be opened",
            "Your captures are safe. The window needs a working graphics driver. Try again, or \
             restart the computer. The tray menu has the log for a report.",
        ),
        false => (
            "The Spyglass window stopped",
            "Your captures are safe, and so are your edits up to the last few seconds. Open the \
             capture again to go on.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_panic_goes_on_and_two_in_a_row_end_the_program() {
        let mut t = Trouble::default();
        let start = Instant::now();
        assert_eq!(t.judge(false, start), Verdict::Fine);
        assert_eq!(t.judge(true, start), Verdict::GoOn);
        assert_eq!(t.judge(true, start + SOON), Verdict::GoOn);
        assert_eq!(t.judge(true, start + SOON * 3 / 2), Verdict::GiveUp);
    }

    #[test]
    fn a_program_that_fails_is_noticed_and_a_normal_end_is_not() {
        // This test program lists its tests, or stumbles over an argument that it does not know.
        for (argument, fails) in [("--unknown-argument", true), ("--list", false)] {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg(argument)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let (send, heard) = std::sync::mpsc::channel();
            watch_studio(child, move |lived| send.send(lived).unwrap());
            let heard = heard.recv_timeout(Duration::from_secs(60));
            assert_eq!(heard.is_ok(), fails, "{argument}");
        }
    }

    #[test]
    fn a_failed_start_and_a_later_crash_are_told_apart() {
        assert!(studio_message(Duration::from_secs(1)).0.contains("opened"));
        assert!(studio_message(Duration::from_secs(600)).1.contains("edits"));
    }
}
