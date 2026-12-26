//! Cuts long sound into pieces that a model can take. The memory of a model grows with the square of
//! the length, and Whisper hears only 30 seconds at a time.
use std::collections::VecDeque;

pub const RATE: u32 = 16_000;
const SECOND: u64 = RATE as u64;
const LONGEST: u64 = 27 * SECOND;
/// Longer silences are left out: Whisper makes up words in them.
const LONGEST_SILENCE: u64 = 3 * SECOND / 2;
/// The detector finds the start of a word a little late.
const MARGIN: u64 = SECOND / 4;

/// Sound with speech in it. `start` counts samples from the start of the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub start: u64,
    pub samples: Vec<f32>,
    /// Where somebody speaks in it, in milliseconds from its start.
    pub speech: Vec<Speech>,
}

/// Where the detector heard somebody: start and end in samples.
pub type Speech = (u64, u64);

#[derive(Default)]
pub struct Cutter {
    /// The sound that may still be needed, and the place of its first sample.
    sound: VecDeque<f32>,
    first: u64,
    /// Speech that is not in a piece yet.
    open: Option<Speech>,
    /// All speech in the sound that is kept.
    heard: Vec<Speech>,
}

impl Cutter {
    pub fn feed(&mut self, samples: &[f32], speech: &[Speech]) -> Vec<Piece> {
        self.sound.extend(samples);
        let mut pieces = self.join(speech);
        // Nothing can be added to it any more.
        let old = self.open.filter(|open| self.end() > open.1 + 2 * LONGEST);
        if let Some(open) = old {
            pieces.push(self.take(open));
            self.open = None;
        }
        // The detector tells of speech after its end, so what is before that must stay a while.
        let keep = self
            .open
            .map_or(self.end().saturating_sub(2 * LONGEST), |o| o.0);
        self.forget(keep.saturating_sub(MARGIN));
        pieces
    }

    pub fn finish(&mut self, speech: &[Speech]) -> Vec<Piece> {
        let mut pieces = self.join(speech);
        pieces.extend(self.open.take().map(|open| self.take(open)));
        pieces
    }

    fn end(&self) -> u64 {
        self.first + self.sound.len() as u64
    }

    fn forget(&mut self, before: u64) {
        let count = before
            .saturating_sub(self.first)
            .min(self.sound.len() as u64);
        self.sound.drain(..count as usize);
        self.first += count;
        self.heard.retain(|s| s.1 > self.first);
    }

    fn join(&mut self, speech: &[Speech]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        self.heard.extend(speech);
        for &(from, to) in speech {
            let mut from = from;
            self.open = Some(match self.open {
                Some(open) if from <= open.1 + LONGEST_SILENCE && to - open.0 <= LONGEST => {
                    (open.0, to)
                }
                earlier => {
                    pieces.extend(earlier.map(|open| self.take(open)));
                    // Somebody who never pauses is cut all the same.
                    while to - from > LONGEST {
                        pieces.push(self.take((from, from + LONGEST)));
                        from += LONGEST;
                    }
                    (from, to)
                }
            });
        }
        pieces
    }

    fn take(&self, (from, to): Speech) -> Piece {
        let start = from.saturating_sub(MARGIN).max(self.first);
        let end = (to + MARGIN).min(self.end());
        let range = (start - self.first) as usize..(end.max(start) - self.first) as usize;
        let ms = |sample: u64| sample.clamp(start, end).saturating_sub(start) * 1000 / SECOND;
        let speech = self.heard.iter().map(|(from, to)| (ms(*from), ms(*to)));
        Piece {
            start,
            samples: self.sound.range(range).copied().collect(),
            speech: speech.filter(|(from, to)| to > from).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds a second at a time, and tells of speech when it is over.
    fn cut(seconds: u64, speech: &[(u64, u64)]) -> Vec<Piece> {
        let mut cutter = Cutter::default();
        let mut pieces = Vec::new();
        for s in 0..seconds {
            let sound = vec![s as f32; SECOND as usize];
            let over: Vec<_> = speech
                .iter()
                .filter(|(_, to)| *to == s + 1)
                .map(|(from, to)| (from * SECOND, to * SECOND))
                .collect();
            pieces.extend(cutter.feed(&sound, &over));
            assert!(cutter.sound.len() as u64 <= 3 * LONGEST + 2 * SECOND);
        }
        pieces.extend(cutter.finish(&[]));
        pieces
    }

    #[test]
    fn short_pauses_stay_and_long_silences_end_a_piece() {
        let pieces = cut(60, &[(2, 5), (6, 9), (30, 34)]);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].start, 2 * SECOND - MARGIN);
        assert_eq!(pieces[0].samples.len() as u64, 7 * SECOND + 2 * MARGIN);
        assert_eq!(pieces[1].samples[MARGIN as usize], 30.0);
        assert_eq!(pieces[0].speech, [(250, 3_250), (4_250, 7_250)]);
    }

    #[test]
    fn no_piece_is_too_long_and_nothing_that_was_said_is_lost() {
        let talk: Vec<_> = (0..20).map(|i| (i * 10, i * 10 + 9)).collect();
        for speech in [talk, vec![(0, 40), (41, 80), (80, 120), (190, 199)]] {
            let pieces = cut(200, &speech);
            assert!(pieces
                .iter()
                .all(|p| p.samples.len() as u64 <= LONGEST + 2 * MARGIN));
            for second in speech.iter().flat_map(|(from, to)| *from..*to) {
                let middle = second * SECOND + SECOND / 2;
                let has = |p: &Piece| (p.start..p.start + p.samples.len() as u64).contains(&middle);
                assert!(pieces.iter().any(has), "second {second}");
            }
        }
        assert!(cut(30, &[]).is_empty());
    }
}
