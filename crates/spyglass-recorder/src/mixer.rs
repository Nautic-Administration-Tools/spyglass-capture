//! Puts the sound of several devices on the timeline of the video. Gaps stay silent, so sound and
//! picture stay together when a device sends nothing.
use spyglass_platform::recording::{Packet, SECOND, SOUND_RATE};
use std::collections::VecDeque;

/// Packets this close to the end of the one before are joined to it, so small differences of the
/// clock make no clicks.
const JITTER: i64 = SOUND_RATE as i64 / 50;
/// Nothing a device sends may lie this far ahead of what was written.
const AHEAD: i64 = 30 * SOUND_RATE as i64;

#[derive(Default)]
pub struct Mixer {
    /// Sums, left and right in turns, from `written` on.
    pending: VecDeque<i32>,
    /// Sample pairs handed out.
    written: i64,
    /// Per device: where its last packet ended.
    ends: Vec<Option<i64>>,
}

/// Sample pairs in a time.
pub fn pairs(time: i64) -> i64 {
    time.saturating_mul(SOUND_RATE.into()) / SECOND
}

impl Mixer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Length of what was handed out, in milliseconds.
    pub fn ms(&self) -> u64 {
        (self.written * 1000 / i64::from(SOUND_RATE)) as u64
    }

    /// `at` is where the packet starts on the timeline, in the units of the clock.
    pub fn add(&mut self, device: usize, at: i64, packet: &Packet) {
        let mut at = pairs(at);
        // Devices come and go, each with its own number.
        if device >= self.ends.len() {
            self.ends.resize(device + 1, None);
        }
        if let Some(end) = self.ends[device] {
            if (at - end).abs() < JITTER {
                at = end;
            }
        }
        let count = (packet.samples.len() / 2) as i64;
        self.ends[device] = Some(at + count);
        // What is already written cannot change.
        let skip = (self.written - at).clamp(0, count);
        let offset = (at + skip - self.written).max(0);
        if offset > AHEAD {
            return;
        }
        let start = offset as usize * 2;
        let rest = &packet.samples[skip as usize * 2..count as usize * 2];
        if self.pending.len() < start + rest.len() {
            self.pending.resize(start + rest.len(), 0);
        }
        for (into, sample) in self.pending.range_mut(start..).zip(rest) {
            *into += i32::from(*sample);
        }
    }

    /// Everything before `until`, with the clock time of its first sample. Empty when nothing
    /// is due.
    pub fn take(&mut self, until: i64) -> (i64, Vec<i16>) {
        let mut out = Vec::new();
        let at = self.take_into(until, &mut out);
        (at, out)
    }

    /// `take` into a buffer that the caller keeps.
    pub fn take_into(&mut self, until: i64, out: &mut Vec<i16>) -> i64 {
        let from = self.written;
        let count = (pairs(until) - from).max(0) as usize * 2;
        let ready = count.min(self.pending.len());
        out.clear();
        // The two halves of the ring, each as one slice.
        let (front, back) = self.pending.as_slices();
        let first = ready.min(front.len());
        for part in [&front[..first], &back[..ready - first]] {
            let clip = |s: &i32| (*s).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            out.extend(part.iter().map(clip));
        }
        self.pending.drain(..ready);
        out.resize(count, 0);
        self.written += count as i64 / 2;
        from * SECOND / i64::from(SOUND_RATE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(value: i16, pairs: usize) -> Packet {
        Packet {
            time: 0,
            samples: vec![value; pairs * 2],
        }
    }

    #[test]
    fn gaps_are_silent_devices_add_up_and_late_sound_is_dropped() {
        let ms = SECOND / 1000;
        let mut mixer = Mixer::new();
        mixer.add(0, 0, &packet(100, 480));
        mixer.add(1, 5 * ms, &packet(32_700, 480));
        // Half a second of nothing, then more.
        mixer.add(0, 500 * ms, &packet(7, 48));
        let (at, out) = mixer.take(501 * ms);
        assert_eq!((at, out.len()), (0, 501 * 48 * 2));
        assert_eq!(out[0], 100);
        assert_eq!(out[5 * 48 * 2], 32_767, "clipped, not wrapped");
        assert_eq!(out[12 * 48 * 2], 32_700);
        assert_eq!(out[100 * 48 * 2], 0);
        assert_eq!(out[500 * 48 * 2], 7);
        mixer.add(1, 0, &packet(9, 48));
        let (at, out) = mixer.take(502 * ms);
        assert_eq!(at, 501 * ms);
        assert!(out.iter().all(|s| *s == 0));
    }

    #[test]
    fn small_clock_differences_are_joined() {
        let mut mixer = Mixer::new();
        mixer.add(0, 0, &packet(1, 480));
        mixer.add(0, SECOND / 100 + SECOND / 500, &packet(1, 480));
        let (_, out) = mixer.take(SECOND / 50);
        assert!(out.iter().all(|s| *s == 1));
    }
}
