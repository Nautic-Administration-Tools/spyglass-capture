//! When the panel fades. Times are seconds.
use std::time::Duration;

pub const FADING: f64 = 0.5;
const FRAME: f64 = 1.0 / 60.0;

#[derive(Debug)]
pub struct Fade {
    since: f64,
    /// Fully visible for this long after it opens or after the pointer leaves.
    visible: f64,
}

impl Fade {
    pub fn new(now: f64, visible: Duration) -> Self {
        Self {
            since: now,
            visible: visible.as_secs_f64(),
        }
    }

    pub fn restart(&mut self, now: f64) {
        self.since = now;
    }

    /// `None` when the panel must close. `hold` keeps it, also in the middle of fading.
    pub fn opacity(&mut self, now: f64, hold: bool) -> Option<f32> {
        if hold {
            self.since = now;
        }
        let faded = (now - self.since - self.visible) / FADING;
        (faded < 1.0).then(|| 1.0 - faded.max(0.0) as f32)
    }

    /// When to paint again. Nothing is painted while the panel only waits.
    pub fn next_change(&self, now: f64) -> Duration {
        let left = self.since + self.visible - now;
        Duration::from_secs_f64(if left > 0.0 { left } else { FRAME })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_after_a_while_and_closes() {
        let mut f = Fade::new(100.0, Duration::from_secs(8));
        assert_eq!(f.opacity(107.9, false), Some(1.0));
        let half = f.opacity(108.0 + FADING / 2.0, false).unwrap();
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(f.opacity(108.0 + FADING, false), None);
    }

    #[test]
    fn hovering_brings_it_back_and_restarts_the_wait() {
        let mut f = Fade::new(-50.0, Duration::from_secs(8));
        f.restart(0.0);
        assert_eq!(f.opacity(8.3, true), Some(1.0));
        assert_eq!(f.opacity(16.0, false), Some(1.0));
        assert_eq!(f.opacity(17.0, false), None);
    }

    #[test]
    fn sleeps_until_the_fade_starts() {
        let f = Fade::new(10.0, Duration::from_secs(8));
        assert_eq!(f.next_change(12.0), Duration::from_secs(6));
        assert!(f.next_change(18.1) < Duration::from_millis(20));
    }
}
