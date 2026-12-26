//! The loudest and the softest of each stretch of sound, for drawing it. Built while the file is
//! read. Coarser levels keep drawing a long recording fast.

/// The finest stretch.
const BUCKET_MS: u64 = 10;
/// How many of a level make one of the next.
const FAN: usize = 8;

/// Lowest and highest sample, -32767 to 32767.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Peak {
    pub low: i16,
    pub high: i16,
}

impl Peak {
    pub fn join(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Peaks {
    /// Frames of 10 ms, and the number of channels that alternate.
    frames_per_bucket: usize,
    channels: usize,
    /// Level 0 has one peak per bucket, each next level one per `FAN` of the one below.
    levels: Vec<Vec<Peak>>,
    /// The bucket that is being filled, and how many frames are in it.
    open: Peak,
    filled: usize,
}

impl Peaks {
    pub fn new(rate: u32, channels: u16) -> Self {
        Self {
            frames_per_bucket: (rate as u64 * BUCKET_MS / 1000).max(1) as usize,
            channels: usize::from(channels.max(1)),
            levels: vec![Vec::new()],
            open: Peak::default(),
            filled: 0,
        }
    }

    /// Takes samples that alternate between the channels.
    pub fn push(&mut self, samples: &[f32]) {
        for frame in samples.chunks_exact(self.channels) {
            for &sample in frame {
                let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
                self.open = self.open.join(Peak {
                    low: value,
                    high: value,
                });
            }
            self.filled += 1;
            if self.filled == self.frames_per_bucket {
                self.close();
            }
        }
    }

    /// Takes the last stretch, which may be shorter than the others.
    pub fn finish(&mut self) {
        if self.filled > 0 {
            self.close();
        }
    }

    fn close(&mut self) {
        let mut peak = std::mem::take(&mut self.open);
        self.filled = 0;
        for level in 0.. {
            if level == self.levels.len() {
                self.levels.push(Vec::new());
            }
            let list = &mut self.levels[level];
            list.push(peak);
            if !list.len().is_multiple_of(FAN) {
                break;
            }
            let group = list[list.len() - FAN..].iter().copied();
            peak = group.reduce(Peak::join).unwrap_or_default();
        }
    }

    /// How much is read so far.
    pub fn length_ms(&self) -> u64 {
        self.levels[0].len() as u64 * BUCKET_MS
    }

    pub fn bytes(&self) -> usize {
        self.levels
            .iter()
            .map(|l| l.len() * size_of::<Peak>())
            .sum()
    }

    /// The lowest and highest between two times. `None`: not read yet.
    pub fn range(&self, from_ms: u64, to_ms: u64) -> Option<Peak> {
        let fine = self.levels[0].len();
        let mut at = ((from_ms / BUCKET_MS) as usize).min(fine);
        let end = (to_ms.div_ceil(BUCKET_MS) as usize).clamp(at, fine);
        let mut found: Option<Peak> = None;
        while at < end {
            // The coarsest level that starts here and does not pass the end.
            let (mut level, mut span) = (0, 1);
            while level + 1 < self.levels.len()
                && at.is_multiple_of(span * FAN)
                && at + span * FAN <= end
                && at / (span * FAN) < self.levels[level + 1].len()
            {
                (level, span) = (level + 1, span * FAN);
            }
            let peak = self.levels[level][at / span];
            found = Some(found.map_or(peak, |f| f.join(peak)));
            at += span;
        }
        found
    }
}
