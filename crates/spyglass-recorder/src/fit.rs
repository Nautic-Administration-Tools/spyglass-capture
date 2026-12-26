//! Brings pictures to a size the video can have: even, at least 64 and at most 4096 x 2304.
use spyglass_core::video::VideoSize;

pub const LARGEST: (u32, u32) = (4096, 2304);
/// Encoders of graphics cards refuse tiny pictures. Smaller areas get black around them.
pub const SMALLEST: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    pub from: (u32, u32),
    /// The part of the video that shows the picture.
    pub shown: (u32, u32),
    /// The size of the video.
    pub size: (u32, u32),
}

impl Fit {
    pub fn of(width: u32, height: u32) -> Self {
        Self::within(width, height, VideoSize::Original)
    }

    /// `most` goes for the shorter side, so an upright video keeps its detail too.
    pub fn within(width: u32, height: u32, most: VideoSize) -> Self {
        let (w, h) = (width.max(1), height.max(1));
        let short = f64::from(most.height().unwrap_or(w.min(h))) / f64::from(w.min(h));
        let scale = (f64::from(LARGEST.0) / f64::from(w))
            .min(f64::from(LARGEST.1) / f64::from(h))
            .min(short)
            .min(1.0);
        let shown = |v: u32| match scale < 1.0 {
            true => (f64::from(v) * scale).floor().max(1.0) as u32,
            // An odd size loses its last row or column.
            false => (v & !1).max(1),
        };
        let shown = (shown(w), shown(h));
        let size = |v: u32| (v & !1).max(SMALLEST);
        Self {
            from: (w, h),
            shown,
            size: (size(shown.0), size(shown.1)),
        }
    }

    /// `source` is BGRA of the size `from`, its rows `pitch` bytes apart. `into` gets BGRA of the
    /// size `size`, without padding. It is black where the picture does not reach, so give it
    /// zeros.
    pub fn apply(&self, source: &[u8], pitch: usize, into: &mut [u8]) {
        let (from, shown, size) = (self.from, self.shown, self.size);
        let scaled = shown.0 + 1 < from.0 || shown.1 + 1 < from.1;
        let at = |v: u32, from: u32, shown: u32| match scaled {
            true => (u64::from(v) * u64::from(from) / u64::from(shown)) as usize,
            false => v as usize,
        };
        let wide = shown.0.min(size.0);
        let columns: Vec<usize> = match scaled {
            true => (0..wide).map(|x| at(x, from.0, shown.0)).collect(),
            false => Vec::new(),
        };
        let row = size.0 as usize * 4;
        for (y, into) in (0..shown.1.min(size.1)).zip(into.chunks_exact_mut(row)) {
            let top = at(y, from.1, shown.1);
            let below = &source[(top + 1).min(from.1 as usize - 1) * pitch..];
            let last = from.0 as usize - 1;
            let from = &source[top * pitch..];
            if scaled {
                // The average of four pixels keeps thin lines and letters readable.
                for (to, &column) in into.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
                    let (a, b) = (column * 4, (column + 1).min(last) * 4);
                    for (c, to) in to.iter_mut().enumerate() {
                        let sum = [from[a + c], from[b + c], below[a + c], below[b + c]];
                        *to = (sum.iter().map(|v| u16::from(*v)).sum::<u16>() / 4) as u8;
                    }
                }
            } else {
                let length = wide as usize * 4;
                into[..length].copy_from_slice(&from[..length]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_within_the_limits() {
        assert_eq!(Fit::of(641, 481).size, (640, 480));
        assert_eq!(Fit::of(1920, 1080).size, (1920, 1080));
        assert_eq!(Fit::of(5120, 2880).size, (4096, 2304));
        assert_eq!(Fit::of(8000, 100).size, (4096, 64));
        assert_eq!(Fit::of(3, 90).size, (64, 90));
        let within = |w, h, most| Fit::within(w, h, most).size;
        assert_eq!(within(2880, 1800, VideoSize::P1080), (1728, 1080));
        assert_eq!(within(1080, 1920, VideoSize::P720), (720, 1280));
        assert_eq!(within(800, 600, VideoSize::P1080), (800, 600));
        let mut out = vec![0; 64 * 64 * 4];
        Fit::of(1, 1).apply(&[1, 2, 3, 4], 4, &mut out);
        assert_eq!(&out[..8], &[1, 2, 3, 4, 0, 0, 0, 0]);
    }
}
