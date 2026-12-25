//! The tray icon. Right after sign-in Explorer can be late, so for a short while the program looks
//! whether the taskbar took the icon, and makes it again when not. After that it stops looking.
use super::{App, UserEvent};
use crate::tray::{self, Press, Tray};
use spyglass_core::log;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Seconds between the looks.
const WAITS: [u64; 6] = [1, 2, 4, 8, 15, 30];

#[derive(Default)]
pub(super) struct Retry {
    next: Option<Instant>,
    looks: usize,
}

impl Retry {
    pub fn start(&mut self, now: Instant) {
        self.looks = 0;
        self.next = Some(now + Duration::from_secs(WAITS[0]));
    }

    /// Whether to look now. `shows` is only asked then. Returns when to come back, if at all.
    fn due(&mut self, now: Instant, shows: impl FnOnce() -> bool) -> (bool, Option<Duration>) {
        let Some(next) = self.next else {
            return (false, None);
        };
        if now < next {
            return (false, Some(next - now));
        }
        if shows() {
            self.next = None;
            return (false, None);
        }
        self.looks += 1;
        let wait = WAITS.get(self.looks).map(|s| Duration::from_secs(*s));
        self.next = wait.map(|w| now + w);
        (true, wait)
    }
}

impl App {
    pub(super) fn tray_state(&self) -> tray::State {
        tray::State {
            has_capture: self.session.flow.has_result(),
            audio_paused: self.session.audio().map(|a| a.now.paused),
            starts: self.session.starts_with_system(),
        }
    }

    pub(super) fn make_tray(&mut self) {
        let proxy = Mutex::new(self.proxy.clone());
        let state = self.tray_state();
        let lines = tray::lines(self.session.available, &self.session.keys, state);
        let tray = Tray::new(lines, move |press| {
            let event = match press {
                Press::Run(command) => UserEvent::Command(command),
                Press::StartWithSystem => UserEvent::StartWithSystem,
                Press::Near => UserEvent::NearTray,
            };
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(event);
            }
        });
        self.tray = match tray {
            Ok(tray) => Some(tray),
            Err(e) => {
                eprintln!("The tray icon could not be shown: {e:#}");
                log::failed("Showing the tray icon", format!("{e:#}"));
                None
            }
        };
        self.session.has_tray = self.tray.is_some();
    }

    /// Brings the menu and the tooltip in step.
    pub(super) fn update_tray(&mut self) {
        let state = self.tray_state();
        if let Some(tray) = &mut self.tray {
            let lines = tray::lines(self.session.available, &self.session.keys, state);
            tray.update(lines, tray::tooltip(state));
        }
    }

    pub(super) fn retry_tray(&mut self) -> Option<Duration> {
        let tray = &self.tray;
        let (again, wait) = self
            .tray_retry
            .due(Instant::now(), || tray.as_ref().is_some_and(Tray::shows));
        if again {
            log::note("The taskbar has no tray icon yet", &[]);
            // The old one first, so that there are never two.
            self.tray = None;
            self.make_tray();
        }
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tries_a_few_times_and_then_stops() {
        let start = Instant::now();
        let mut retry = Retry::default();
        assert_eq!(retry.due(start, || false), (false, None), "not asked");
        retry.start(start);
        assert!(!retry.due(start, || false).0);
        let (mut now, mut times) = (start, 0);
        loop {
            now += Duration::from_secs(60);
            let (again, wait) = retry.due(now, || false);
            times += usize::from(again);
            if wait.is_none() {
                break;
            }
        }
        assert_eq!(times, WAITS.len());
        assert_eq!(retry.due(now, || false), (false, None));
        retry.start(now);
        now += Duration::from_secs(2);
        assert_eq!(retry.due(now, || true), (false, None), "it is there");
    }
}
