//! Editing a sound recording. The edit is a list of pieces of the original, so nothing is ever
//! lost: the original is only read. All times are in milliseconds.
mod history;
mod peaks;
mod render;
#[cfg(test)]
mod tests;

pub use history::History;
pub use peaks::{Peak, Peaks};
pub use render::{Original, Render};

use crate::ai::Segment;

/// Louder than this only adds noise.
pub const MOST_GAIN: f32 = 8.0;

/// A change of loudness over a stretch of the original, so that it stays with the sound when
/// pieces are cut and moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    /// May lie before the start of the original, for a fade over pieces that were moved.
    pub from_ms: i64,
    pub to_ms: i64,
    /// From silent to full. Otherwise from full to silent.
    pub up: bool,
}

impl Ramp {
    fn factor(&self, original_ms: f64) -> f32 {
        let (from, to) = (self.from_ms as f64, self.to_ms as f64);
        if original_ms < from || original_ms >= to {
            return 1.0;
        }
        let part = ((original_ms - from) / (to - from)) as f32;
        if self.up {
            part
        } else {
            1.0 - part
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// The stretch of the original.
    pub from_ms: u64,
    pub to_ms: u64,
    pub gain: f32,
    pub silent: bool,
    pub ramps: Vec<Ramp>,
}

impl Piece {
    fn whole(length_ms: u64) -> Self {
        Self {
            from_ms: 0,
            to_ms: length_ms,
            gain: 1.0,
            silent: false,
            ramps: Vec::new(),
        }
    }

    pub fn length(&self) -> u64 {
        self.to_ms - self.from_ms
    }

    /// How loud the original is played at this time of it.
    pub fn loudness(&self, original_ms: f64) -> f32 {
        if self.silent {
            return 0.0;
        }
        let ramps = self.ramps.iter();
        ramps.fold(self.gain, |gain, ramp| gain * ramp.factor(original_ms))
    }

    /// Without the ramps that no longer touch it.
    fn part(&self, from_ms: u64, to_ms: u64) -> Self {
        let mut part = Self {
            from_ms,
            to_ms,
            ..self.clone()
        };
        part.ramps
            .retain(|r| r.from_ms < to_ms as i64 && r.to_ms > from_ms as i64);
        part
    }
}

/// What is heard, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pieces: Vec<Piece>,
    original_ms: u64,
}

/// A line of the transcript, at its place in the edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// Which line of the original transcript.
    pub index: usize,
    pub segment: Segment,
}

impl Edit {
    pub fn new(length_ms: u64) -> Self {
        Self {
            pieces: match length_ms {
                0 => Vec::new(),
                _ => vec![Piece::whole(length_ms)],
            },
            original_ms: length_ms,
        }
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    pub fn original_length(&self) -> u64 {
        self.original_ms
    }

    pub fn length(&self) -> u64 {
        self.pieces.iter().map(Piece::length).sum()
    }

    /// Nothing differs from the original.
    pub fn is_unchanged(&self) -> bool {
        *self == Self::new(self.original_ms)
    }

    /// The pieces with the time at which each starts in the edit.
    pub fn placed(&self) -> impl Iterator<Item = (u64, &Piece)> {
        self.pieces.iter().scan(0, |at, piece| {
            let start = *at;
            *at += piece.length();
            Some((start, piece))
        })
    }

    /// The time in the original that is heard at this time of the edit.
    pub fn original_at(&self, ms: u64) -> Option<u64> {
        let found = self
            .placed()
            .find(|(start, p)| ms >= *start && ms < start + p.length());
        found.map(|(start, p)| p.from_ms + (ms - start))
    }

    /// Where this time of the original is first heard. `None`: it was cut out.
    pub fn edit_at(&self, original_ms: u64) -> Option<u64> {
        let found = self
            .placed()
            .find(|(_, p)| original_ms >= p.from_ms && original_ms < p.to_ms);
        found.map(|(start, p)| start + (original_ms - p.from_ms))
    }

    /// Cuts the piece that holds this time in two, and gives the number of the piece that starts
    /// there.
    fn split(&mut self, ms: u64) -> usize {
        let mut start = 0;
        for i in 0..self.pieces.len() {
            let length = self.pieces[i].length();
            if ms == start {
                return i;
            }
            if ms < start + length {
                let piece = self.pieces[i].clone();
                let middle = piece.from_ms + (ms - start);
                self.pieces[i] = piece.part(piece.from_ms, middle);
                self.pieces.insert(i + 1, piece.part(middle, piece.to_ms));
                return i + 1;
            }
            start += length;
        }
        self.pieces.len()
    }

    /// The numbers of the pieces that make up exactly this stretch.
    fn between(&mut self, from_ms: u64, to_ms: u64) -> std::ops::Range<usize> {
        let to_ms = to_ms.min(self.length());
        let first = self.split(from_ms.min(to_ms));
        first..self.split(to_ms)
    }

    /// Puts pieces that follow on each other together again.
    fn tidy(&mut self) {
        self.pieces.retain(|p| p.to_ms > p.from_ms);
        self.pieces.dedup_by(|next, last| {
            let same = last.to_ms == next.from_ms
                && last.gain == next.gain
                && last.silent == next.silent
                && last.ramps == next.ramps;
            if same {
                last.to_ms = next.to_ms;
            }
            same
        });
    }

    fn change(&mut self, from_ms: u64, to_ms: u64, mut with: impl FnMut(&mut Piece)) {
        let range = self.between(from_ms, to_ms);
        self.pieces[range].iter_mut().for_each(&mut with);
        self.tidy();
    }

    pub fn delete(&mut self, from_ms: u64, to_ms: u64) {
        let range = self.between(from_ms, to_ms);
        self.pieces.drain(range);
        self.tidy();
    }

    pub fn keep(&mut self, from_ms: u64, to_ms: u64) {
        let range = self.between(from_ms, to_ms);
        self.pieces = self.pieces.drain(range).collect();
        self.tidy();
    }

    pub fn silence(&mut self, from_ms: u64, to_ms: u64) {
        self.change(from_ms, to_ms, |p| {
            p.silent = true;
            p.ramps.clear();
        });
    }

    /// Louder above 1, softer below.
    pub fn gain(&mut self, from_ms: u64, to_ms: u64, factor: f32) {
        self.change(from_ms, to_ms, |p| {
            p.gain = (p.gain * factor).clamp(0.05, MOST_GAIN);
        });
    }

    pub fn fade_in(&mut self, from_ms: u64, to_ms: u64) {
        self.fade(from_ms, to_ms, true);
    }

    pub fn fade_out(&mut self, from_ms: u64, to_ms: u64) {
        self.fade(from_ms, to_ms, false);
    }

    /// A ramp goes in original time, so each piece of the stretch gets its part of the whole fade.
    fn fade(&mut self, from_ms: u64, to_ms: u64, up: bool) {
        let to_ms = to_ms.min(self.length());
        let length = to_ms.saturating_sub(from_ms) as i64;
        if length == 0 {
            return;
        }
        let range = self.between(from_ms, to_ms);
        let mut before = 0;
        for piece in &mut self.pieces[range] {
            // The ramp may start before the piece and end after it.
            let from = piece.from_ms as i64 - before;
            let ramp = Ramp {
                from_ms: from,
                to_ms: from + length,
                up,
            };
            piece.ramps.push(ramp);
            before += piece.length() as i64;
        }
        self.tidy();
    }

    pub fn copy(&self, from_ms: u64, to_ms: u64) -> Vec<Piece> {
        let mut other = self.clone();
        let range = other.between(from_ms, to_ms);
        other.pieces.drain(range).collect()
    }

    /// Puts copied pieces in at `at_ms`.
    pub fn insert(&mut self, at_ms: u64, pieces: &[Piece]) {
        let at = self.split(at_ms.min(self.length()));
        self.pieces.splice(at..at, pieces.iter().cloned());
        self.tidy();
    }

    /// Moves a stretch so that it starts at `to_ms`, counted before the move. Gives where it is
    /// now, or `None` when it did not move.
    pub fn move_range(&mut self, from_ms: u64, to_ms: u64, at_ms: u64) -> Option<(u64, u64)> {
        let to_ms = to_ms.min(self.length());
        if to_ms <= from_ms || (from_ms..=to_ms).contains(&at_ms) {
            return None;
        }
        let pieces = self.copy(from_ms, to_ms);
        let length = to_ms - from_ms;
        let at = if at_ms > to_ms { at_ms - length } else { at_ms };
        self.delete(from_ms, to_ms);
        let at = at.min(self.length());
        self.insert(at, &pieces);
        Some((at, at + length))
    }

    /// The transcript as it is heard now. A line goes where its middle is, so a line is never
    /// there twice by a cut through it.
    pub fn said(&self, segments: &[Segment]) -> Vec<Said> {
        let mut said = Vec::new();
        for (start, piece) in self.placed() {
            if piece.silent {
                continue;
            }
            for (index, segment) in segments.iter().enumerate() {
                let middle = segment.from_ms + segment.to_ms.saturating_sub(segment.from_ms) / 2;
                if middle < piece.from_ms || middle >= piece.to_ms {
                    continue;
                }
                let place = |ms: u64| start + ms.clamp(piece.from_ms, piece.to_ms) - piece.from_ms;
                let mut segment = segment.clone();
                (segment.from_ms, segment.to_ms) = (place(segment.from_ms), place(segment.to_ms));
                said.push(Said { index, segment });
            }
        }
        said.sort_by_key(|s| s.segment.from_ms);
        said
    }
}
