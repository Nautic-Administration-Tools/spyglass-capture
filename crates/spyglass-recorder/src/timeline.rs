//! Where a moment of the clock lies in a recording: the paused time is left out, and so is time in
//! which the computer slept.
use spyglass_platform::recording::SECOND;

/// A longer silence of the recorder itself means that the computer slept.
const SLEPT: i64 = 10 * SECOND;

pub struct Timeline {
    start: i64,
    paused_total: i64,
    paused_since: Option<i64>,
    /// Sound from before this moment belongs to a pause.
    resumed: i64,
    seen: i64,
}

impl Timeline {
    pub fn new(now: i64) -> Self {
        Self {
            start: now,
            paused_total: 0,
            paused_since: None,
            resumed: now,
            seen: now,
        }
    }

    /// Call it often, before anything else of one step.
    pub fn tick(&mut self, now: i64) {
        if now - self.seen > SLEPT && self.paused_since.is_none() {
            self.paused_total += now - self.seen;
            self.resumed = now;
        }
        self.seen = now;
    }

    /// Recorded time so far.
    pub fn active(&self, now: i64) -> i64 {
        self.paused_since.unwrap_or(now) - self.start - self.paused_total
    }

    pub fn is_paused(&self) -> bool {
        self.paused_since.is_some()
    }

    pub fn pause(&mut self, now: i64) {
        self.paused_since.get_or_insert(now);
    }

    pub fn resume(&mut self, now: i64) {
        if let Some(since) = self.paused_since.take() {
            self.paused_total += now - since;
            self.resumed = now;
        }
    }

    /// Where sound of this clock time goes, or `None` when it belongs to a pause. `slack` allows
    /// sound from a moment before the start.
    pub fn place(&self, time: i64, slack: i64) -> Option<i64> {
        (self.paused_since.is_none() && time >= self.resumed - slack)
            .then(|| time - self.start - self.paused_total)
    }
}
