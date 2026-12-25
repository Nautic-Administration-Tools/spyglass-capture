//! Resizes images, or only a part of the result, so the preview can refresh a small area.
use spyglass_core::{Bitmap, Rect};

#[derive(Clone, Copy)]
pub enum Filter {
    /// Soft and free of halos. For the preview.
    Smooth,
    /// Keeps text crisp. For the resize effect.
    Sharp,
}

impl Filter {
    fn reach(self) -> f32 {
        match self {
            Filter::Smooth => 1.0,
            Filter::Sharp => 2.0,
        }
    }
    fn weight(self, x: f32) -> f32 {
        let x = x.abs();
        match self {
            Filter::Smooth => (1.0 - x).max(0.0),
            // Catmull-Rom.
            Filter::Sharp if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
            Filter::Sharp if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
            Filter::Sharp => 0.0,
        }
    }
}

/// The source positions that make one output position.
struct Taps {
    first: usize,
    weights: Vec<f32>,
}

fn taps(source: u32, target: u32, range: std::ops::Range<u32>, filter: Filter) -> Vec<Taps> {
    let ratio = source as f64 / target as f64;
    let stretch = ratio.max(1.0) as f32;
    range
        .map(|i| {
            let center = ((i as f64 + 0.5) * ratio - 0.5) as f32;
            let reach = filter.reach() * stretch;
            let first = (center - reach).ceil().max(0.0) as usize;
            let last = ((center + reach).floor().max(0.0) as usize).min(source as usize - 1);
            let first = first.min(last);
            let mut weights: Vec<f32> = (first..=last)
                .map(|s| filter.weight((s as f32 - center) / stretch))
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum.abs() < 1e-6 {
                let even = 1.0 / weights.len() as f32;
                weights.fill(even);
            } else {
                weights.iter_mut().for_each(|w| *w /= sum);
            }
            Taps { first, weights }
        })
        .collect()
}

/// The pixels of `part` of the image scaled to `width` x `height`. `part` must lie inside it.
/// `None` when cancelled. The result does not depend on how the image is split into parts.
pub fn resample(
    source: &Bitmap,
    (width, height): (u32, u32),
    part: Rect,
    filter: Filter,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<u8>> {
    let mut out = vec![0; part.width as usize * part.height as usize * 4];
    if out.is_empty() || source.width() == 0 || source.height() == 0 {
        return Some(out);
    }
    let columns = taps(
        source.width(),
        width,
        part.x as u32..part.right() as u32,
        filter,
    );
    let rows = taps(
        source.height(),
        height,
        part.y as u32..part.bottom() as u32,
        filter,
    );
    let stride = part.width as usize * 4;
    let threads = if out.len() < 1 << 20 {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
    };
    if threads == 1 {
        return band(source, &columns, &rows, &mut out, stride, cancelled).then_some(out);
    }
    let share = rows.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let work = out.chunks_mut(share * stride).zip(rows.chunks(share));
        let handles: Vec<_> = work
            .map(|(out, rows)| {
                let columns = &columns;
                scope.spawn(move || band(source, columns, rows, out, stride, cancelled))
            })
            .collect();
        handles.into_iter().all(|h| h.join().unwrap_or(false))
    })
    .then_some(out)
}

fn band(
    source: &Bitmap,
    columns: &[Taps],
    rows: &[Taps],
    out: &mut [u8],
    stride: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> bool {
    let left = columns.iter().map(|t| t.first).min().unwrap_or(0);
    let right = columns
        .iter()
        .map(|t| t.first + t.weights.len())
        .max()
        .unwrap_or(0);
    let mut line = vec![[0f32; 4]; right - left];
    for (row, out) in rows.iter().zip(out.chunks_exact_mut(stride)) {
        if cancelled() {
            return false;
        }
        line.fill([0.0; 4]);
        for (i, w) in row.weights.iter().enumerate() {
            let start = (row.first + i) * source.width() as usize;
            let pixels = &source.pixels()[(start + left) * 4..(start + right) * 4];
            for (sum, px) in line.iter_mut().zip(pixels.as_chunks::<4>().0.iter()) {
                // Premultiplied, so hidden colour in clear pixels does not bleed out.
                let a = px[3] as f32 * w;
                let k = a / 255.0;
                sum[0] += px[0] as f32 * k;
                sum[1] += px[1] as f32 * k;
                sum[2] += px[2] as f32 * k;
                sum[3] += a;
            }
        }
        for (column, px) in columns.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
            let mut sum = [0f32; 4];
            for (v, w) in line[column.first - left..].iter().zip(&column.weights) {
                for c in 0..4 {
                    sum[c] += v[c] * w;
                }
            }
            if sum[3] >= 0.5 {
                let k = 255.0 / sum[3];
                for c in 0..3 {
                    px[c] = (sum[c] * k + 0.5) as u8;
                }
                px[3] = (sum[3] + 0.5) as u8;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_equals_the_same_part_of_the_whole() {
        let mut image = Bitmap::new(97, 61);
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            *p = (i * 7919 % 251) as u8;
        }
        let whole = |f| resample(&image, (40, 25), Rect::new(0, 0, 40, 25), f, &|| false).unwrap();
        for f in [Filter::Smooth, Filter::Sharp] {
            let all = Bitmap::from_rgba(40, 25, whole(f)).unwrap();
            let part = Rect::new(11, 7, 9, 13);
            let got = resample(&image, (40, 25), part, f, &|| false).unwrap();
            assert_eq!(got, all.crop(part).unwrap().into_pixels());
        }
        assert!(resample(
            &image,
            (40, 25),
            Rect::new(0, 0, 4, 4),
            Filter::Sharp,
            &|| true
        )
        .is_none());
    }
}
