//! Nobody may get stuck behind the overlay, which covers every screen. Escape needs the keyboard, so
//! the overlay also goes away when it loses the keyboard, when it never gets it and nobody uses
//! the mouse, and when Windows locks the screen. A right click and a finger work at any time.
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};

/// How often to look while the overlay is open.
const LOOK: Duration = Duration::from_millis(250);
/// The keyboard moves between the windows of the overlay, so a short gap means nothing.
const GAP: Duration = Duration::from_millis(300);
/// Without the keyboard and without any use of the mouse.
const UNUSED: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leave {
    /// The user went to another program, or the screen is locked.
    Quietly,
    /// Another program kept the keyboard. The user may not know what happened.
    NeverHeard,
}

#[derive(Debug)]
pub(super) struct WayOut {
    had_keyboard: bool,
    /// When a look first found the keyboard gone.
    lost: Option<Instant>,
    /// The start, or the last use of the mouse.
    last_use: Instant,
}

impl WayOut {
    pub fn new(now: Instant) -> Self {
        Self {
            had_keyboard: false,
            lost: None,
            last_use: now,
        }
    }

    /// The mouse or a finger reached the overlay, so the user can right-click too.
    pub fn used(&mut self, now: Instant) {
        self.last_use = now;
    }

    /// Returns when to look again, or why the overlay must close now.
    pub fn look(&mut self, keyboard: bool, locked: bool, now: Instant) -> Result<Duration, Leave> {
        if locked {
            return Err(Leave::Quietly);
        }
        if keyboard {
            (self.had_keyboard, self.lost) = (true, None);
            return Ok(LOOK);
        }
        let (since, limit, leave) = match self.had_keyboard {
            true => (*self.lost.get_or_insert(now), GAP, Leave::Quietly),
            false => (self.last_use, UNUSED, Leave::NeverHeard),
        };
        let left = limit.saturating_sub(now.saturating_duration_since(since));
        match left.is_zero() {
            true => Err(leave),
            false => Ok(left.min(LOOK)),
        }
    }
}

/// The toolkit reports a finger or a pen instead of the mouse, never both. Without this the overlay
/// and the panel would not answer to them at all.
pub(super) fn as_mouse(touch: &Touch) -> Vec<WindowEvent> {
    let device_id = touch.device_id;
    let moved = WindowEvent::CursorMoved {
        device_id,
        position: touch.location,
    };
    let button = |state, button| WindowEvent::MouseInput {
        device_id,
        state,
        button,
    };
    // Nothing stays under a finger that is gone.
    let left = WindowEvent::CursorLeft { device_id };
    match touch.phase {
        TouchPhase::Started => vec![moved, button(ElementState::Pressed, MouseButton::Left)],
        TouchPhase::Moved => vec![moved],
        TouchPhase::Ended => vec![
            moved,
            button(ElementState::Released, MouseButton::Left),
            left,
        ],
        // The system took the finger away, for example for a gesture. That finishes no capture.
        TouchPhase::Cancelled => vec![button(ElementState::Pressed, MouseButton::Right), left],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::{dpi::PhysicalPosition, event::DeviceId};

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// Looks as the event loop does. Returns when and why the overlay closed.
    fn closes(
        way: &mut WayOut,
        start: Instant,
        keyboard: impl Fn(Duration) -> bool,
        locked: impl Fn(Duration) -> bool,
    ) -> Option<(Duration, Leave)> {
        let mut passed = Duration::ZERO;
        while passed < Duration::from_secs(60) {
            match way.look(keyboard(passed), locked(passed), start + passed) {
                Ok(wait) => {
                    assert!(!wait.is_zero() && wait <= LOOK);
                    passed += wait;
                }
                Err(leave) => return Some((passed, leave)),
            }
        }
        None
    }

    #[test]
    fn it_stays_as_long_as_it_has_the_keyboard() {
        let start = Instant::now();
        assert_eq!(
            closes(&mut WayOut::new(start), start, |_| true, |_| false),
            None
        );
    }

    #[test]
    fn it_closes_soon_after_the_keyboard_is_lost_whatever_the_mouse_does() {
        let start = Instant::now();
        let mut way = WayOut::new(start);
        assert!(way.look(true, false, start).is_ok());
        way.used(start + ms(250));
        assert!(way.look(false, false, start + ms(250)).is_ok());
        way.used(start + ms(549));
        assert_eq!(way.look(false, false, start + ms(550)), Err(Leave::Quietly));
    }

    #[test]
    fn the_keyboard_may_move_between_two_screens() {
        let start = Instant::now();
        let gap = |t: Duration| !(ms(1000)..ms(1200)).contains(&t);
        assert_eq!(closes(&mut WayOut::new(start), start, gap, |_| false), None);
    }

    #[test]
    fn it_closes_when_it_never_gets_the_keyboard_and_nobody_uses_it() {
        let start = Instant::now();
        let mut way = WayOut::new(start);
        let closed = closes(&mut way, start, |_| false, |_| false);
        assert_eq!(closed, Some((UNUSED, Leave::NeverHeard)));

        // Somebody who draws with the mouse gets the time to finish.
        let mut way = WayOut::new(start);
        way.used(start + ms(9_000));
        assert!(way.look(false, false, start + ms(18_900)).is_ok());
        assert_eq!(
            way.look(false, false, start + ms(19_000)),
            Err(Leave::NeverHeard)
        );
    }

    #[test]
    fn a_locked_screen_closes_it_even_with_the_keyboard() {
        let start = Instant::now();
        let locked = |t| t >= ms(500);
        let closed = closes(&mut WayOut::new(start), start, |_| true, locked);
        assert_eq!(closed, Some((ms(500), Leave::Quietly)));
    }

    #[test]
    fn a_finger_works_as_the_mouse_and_a_lost_one_finishes_nothing() {
        let events = |phase| {
            let touch = Touch {
                device_id: DeviceId::dummy(),
                phase,
                location: PhysicalPosition::new(3.0, 4.0),
                force: None,
                id: 7,
            };
            let name = |e: WindowEvent| match e {
                WindowEvent::CursorMoved { position, .. } => {
                    assert_eq!(position, touch.location);
                    "move"
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => "press",
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => "release",
                WindowEvent::MouseInput { .. } => "cancel",
                WindowEvent::CursorLeft { .. } => "left",
                other => panic!("{other:?}"),
            };
            as_mouse(&touch).into_iter().map(name).collect::<Vec<_>>()
        };
        assert_eq!(events(TouchPhase::Started), ["move", "press"]);
        assert_eq!(events(TouchPhase::Moved), ["move"]);
        assert_eq!(events(TouchPhase::Ended), ["move", "release", "left"]);
        assert_eq!(events(TouchPhase::Cancelled), ["cancel", "left"]);
    }
}
