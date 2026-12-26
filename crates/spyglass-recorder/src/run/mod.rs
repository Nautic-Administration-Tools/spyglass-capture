//! The three things the recorder can do, from their request to their last report.
mod audio;
mod choose;
mod files;
mod video;

pub(crate) use audio::audio;
pub(crate) use choose::choose;
use files::ask_for;
pub(crate) use files::discard_if_empty;
pub(crate) use video::video;

use spyglass_core::recording::Report;
use spyglass_platform::recording::{Clock, SECOND};
use std::{rc::Rc, time::Duration};

/// How often the resident hears the length, which is also the sign of life.
const BEAT: i64 = SECOND / 2;
const LEVELS: i64 = SECOND / 8;

type Tell<'a> = dyn FnMut(&Report) + 'a;

/// Says when something is due again.
struct Every {
    clock: Rc<dyn Clock>,
    each: i64,
    last: i64,
}

impl Every {
    fn new(clock: &Rc<dyn Clock>, each: i64) -> Self {
        Self {
            clock: clock.clone(),
            each,
            last: clock.now(),
        }
    }

    fn due(&mut self) -> bool {
        let now = self.clock.now();
        let due = now - self.last >= self.each;
        if due {
            // In step, also when a look comes a little late. After a long gap it starts again.
            self.last = match now - self.last < 2 * self.each {
                true => self.last + self.each,
                false => now,
            };
        }
        due
    }

    /// How long until it is due.
    fn left(&self) -> Duration {
        let left = (self.last + self.each - self.clock.now()).clamp(0, self.each);
        Duration::from_nanos(left as u64 * 100)
    }
}

/// Reports a `Notice` when what is missing changes.
fn notice(said: &mut Option<String>, now: Option<String>, tell: &mut Tell) {
    if *said != now {
        *said = now;
        tell(&Report::Notice { text: said.clone() });
    }
}
