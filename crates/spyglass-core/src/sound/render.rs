//! Gives the samples of an edit from the samples of the original, a stretch at a time.
use super::{Edit, Piece};

/// The samples of the original file, at the rate and with the channels of the output.
pub trait Original {
    fn seek(&mut self, ms: u64) -> Result<(), String>;
    /// `None` at the end.
    fn read(&mut self) -> Result<Option<Vec<f32>>, String>;
}

/// Frames that one call gives at most.
const MOST: u64 = 4_096;

pub struct Render {
    rate: u64,
    channels: usize,
    pieces: Vec<Piece>,
    /// The piece being rendered and how many of its frames are done.
    at: usize,
    done: u64,
    /// Read ahead and not used yet, and the frame of the original that it starts with.
    held: Vec<f32>,
    held_from: Option<u64>,
}

impl Render {
    /// Starts at `from_ms` of the edit.
    pub fn new(edit: &Edit, rate: u32, channels: u16, from_ms: u64) -> Self {
        let mut render = Self {
            rate: u64::from(rate),
            channels: usize::from(channels.max(1)),
            pieces: edit.pieces().to_vec(),
            at: 0,
            done: 0,
            held: Vec::new(),
            held_from: None,
        };
        let mut left = from_ms;
        while let Some(piece) = render.pieces.get(render.at) {
            if left < piece.length() {
                render.done = render.frames(left);
                break;
            }
            left -= piece.length();
            render.at += 1;
        }
        render
    }

    fn frames(&self, ms: u64) -> u64 {
        ms * self.rate / 1000
    }

    /// Frames that are left.
    pub fn frames_left(&self) -> u64 {
        let pieces = self.pieces.iter().skip(self.at);
        let total: u64 = pieces.map(|p| self.frames(p.length())).sum();
        total.saturating_sub(self.done)
    }

    /// The next stretch, or `None` at the end.
    pub fn next(&mut self, original: &mut impl Original) -> Result<Option<Vec<f32>>, String> {
        loop {
            let Some(piece) = self.pieces.get(self.at) else {
                return Ok(None);
            };
            let total = self.frames(piece.length());
            if self.done >= total {
                (self.at, self.done) = (self.at + 1, 0);
                continue;
            }
            let count = (total - self.done).min(MOST) as usize;
            let from = self.frames(piece.from_ms) + self.done;
            let mut out = if piece.silent {
                vec![0.0; count * self.channels]
            } else {
                self.take(original, from, count)?
            };
            let piece = &self.pieces[self.at];
            if !piece.silent && (piece.gain != 1.0 || !piece.ramps.is_empty()) {
                for (i, frame) in out.chunks_mut(self.channels).enumerate() {
                    let ms = (from + i as u64) as f64 * 1000.0 / self.rate as f64;
                    let gain = piece.loudness(ms);
                    frame
                        .iter_mut()
                        .for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
                }
            }
            self.done += (out.len() / self.channels) as u64;
            return Ok(Some(out));
        }
    }

    /// `count` frames of the original from frame `from`. A file that ends early gives silence, so
    /// that the length of the edit stays true.
    fn take(
        &mut self,
        original: &mut impl Original,
        from: u64,
        count: usize,
    ) -> Result<Vec<f32>, String> {
        if self.held_from != Some(from) {
            original.seek(from * 1000 / self.rate)?;
            self.held.clear();
            // A seek goes to a whole millisecond.
            let landed = from * 1000 / self.rate * self.rate / 1000;
            let skip = (from - landed) as usize * self.channels;
            self.fill(original, skip)?;
            self.held.drain(..skip.min(self.held.len()));
        }
        let wanted = count * self.channels;
        self.fill(original, wanted)?;
        self.held.resize(self.held.len().max(wanted), 0.0);
        let out = self.held.drain(..wanted).collect();
        self.held_from = Some(from + count as u64);
        Ok(out)
    }

    fn fill(&mut self, original: &mut impl Original, wanted: usize) -> Result<(), String> {
        while self.held.len() < wanted {
            match original.read()? {
                Some(more) => self.held.extend(more),
                None => break,
            }
        }
        Ok(())
    }
}
