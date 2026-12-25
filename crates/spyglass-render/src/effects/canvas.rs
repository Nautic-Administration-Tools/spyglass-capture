//! Effects that change the size or the edge of the image.
use super::{check, check_size, Settings};
use crate::resample::{resample, Filter};
use spyglass_core::{job::JobContext, registry::Problem, Bitmap, Rect};

pub fn border(input: &Bitmap, set: &Settings, job: &JobContext) -> Result<Bitmap, Problem> {
    let edge = set.number("width").round() as u32;
    let mut out = larger(input, edge, edge, edge)?;
    let color = set.color("color");
    let stride = out.width() as usize * 4;
    let (edge, side) = (edge as usize, edge as usize * 4);
    let last = edge + input.height() as usize;
    for (y, row) in out.pixels_mut().chunks_exact_mut(stride).enumerate() {
        check(job)?;
        row.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p.copy_from_slice(&color));
        if (edge..last).contains(&y) {
            row[side..stride - side].copy_from_slice(line(input, y - edge));
        }
    }
    Ok(out)
}

fn line(image: &Bitmap, y: usize) -> &[u8] {
    let stride = image.width() as usize * 4;
    &image.pixels()[y * stride..(y + 1) * stride]
}

/// A clear image with room on each side.
fn larger(input: &Bitmap, side: u32, top: u32, bottom: u32) -> Result<Bitmap, Problem> {
    let width = input.width() as u64 + side as u64 * 2;
    let height = input.height() as u64 + top as u64 + bottom as u64;
    let (w, h) = check_size(width, height)?;
    Ok(Bitmap::new(w, h))
}

pub fn shadow(input: &Bitmap, set: &Settings, job: &JobContext) -> Result<Bitmap, Problem> {
    let size = set.number("size").round() as u32;
    let strength = set.number("strength") / 100.0;
    let drop = size.div_ceil(3);
    let mut out = larger(input, size, size, size + drop)?;
    let (w, h) = (out.width() as usize, out.height() as usize);
    let (left, top) = (size as usize, size as usize);
    let mut mask = vec![0u16; w * h];
    for y in 0..input.height() as usize {
        let row = &mut mask[(y + top + drop as usize) * w + left..];
        for (m, px) in row.iter_mut().zip(line(input, y).as_chunks::<4>().0.iter()) {
            *m = px[3] as u16 * 257;
        }
    }
    // Three passes reach three times the radius, which must stay within the new edge.
    let radius = (size / 3).max(1) as usize;
    for pass in 0..3u8 {
        blur_rows(&mut mask, w, radius, job)?;
        blur_columns(&mut mask, w, radius, job)?;
        job.progress(30 * (pass + 1));
    }
    let stride = w * 4;
    for (y, row) in out.pixels_mut().chunks_exact_mut(stride).enumerate() {
        check(job)?;
        for (px, m) in row.as_chunks_mut::<4>().0.iter_mut().zip(&mask[y * w..]) {
            px.copy_from_slice(&[10, 16, 28, (*m as f32 / 257.0 * strength + 0.5) as u8]);
        }
        if y < top || y >= top + input.height() as usize {
            continue;
        }
        let inner = &mut row[left * 4..stride - left * 4];
        for (px, over) in inner
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(line(input, y - top).as_chunks::<4>().0.iter())
        {
            blend(px, over);
        }
    }
    Ok(out)
}

/// Draws `over` on `px`. Both are straight alpha.
fn blend(px: &mut [u8], over: &[u8]) {
    if over[3] == 255 {
        px.copy_from_slice(over);
        return;
    }
    let (a, b) = (over[3] as f32 / 255.0, px[3] as f32 / 255.0);
    let alpha = a + b * (1.0 - a);
    if alpha <= 0.0 {
        return;
    }
    for c in 0..3 {
        let v = (over[c] as f32 * a + px[c] as f32 * b * (1.0 - a)) / alpha;
        px[c] = (v + 0.5) as u8;
    }
    px[3] = (alpha * 255.0 + 0.5) as u8;
}

/// Running averages. Outside the mask counts as clear.
fn blur_rows(mask: &mut [u16], width: usize, r: usize, job: &JobContext) -> Result<(), Problem> {
    let mut old = vec![0u16; width];
    for row in mask.chunks_exact_mut(width) {
        check(job)?;
        old.copy_from_slice(row);
        let mut sum: u32 = old.iter().take(r).map(|v| *v as u32).sum();
        for x in 0..width {
            sum += old.get(x + r).map_or(0, |v| *v as u32);
            row[x] = (sum / (2 * r as u32 + 1)) as u16;
            sum -= if x >= r { old[x - r] as u32 } else { 0 };
        }
    }
    Ok(())
}

/// Works row by row over all columns at once, which is kinder to the cache.
fn blur_columns(mask: &mut [u16], width: usize, r: usize, job: &JobContext) -> Result<(), Problem> {
    let old = mask.to_vec();
    let height = mask.len() / width;
    let mut sums = vec![0u32; width];
    let add = |sums: &mut [u32], y: usize| {
        if y < height {
            sums.iter_mut()
                .zip(&old[y * width..])
                .for_each(|(s, v)| *s += *v as u32);
        }
    };
    (0..r).for_each(|y| add(&mut sums, y));
    for (y, row) in mask.chunks_exact_mut(width).enumerate() {
        check(job)?;
        add(&mut sums, y + r);
        row.iter_mut()
            .zip(&sums)
            .for_each(|(m, s)| *m = (s / (2 * r as u32 + 1)) as u16);
        if y >= r {
            let gone = &old[(y - r) * width..];
            sums.iter_mut().zip(gone).for_each(|(s, v)| *s -= *v as u32);
        }
    }
    Ok(())
}

pub fn rounded_corners(
    input: &Bitmap,
    set: &Settings,
    job: &JobContext,
) -> Result<Bitmap, Problem> {
    let mut out = input.clone();
    let (w, h) = (input.width() as usize, input.height() as usize);
    let radius = set.number("radius").min(w.min(h) as f32 / 2.0);
    let side = radius.ceil() as usize;
    for y in (0..side).chain(h.saturating_sub(side).max(side)..h) {
        check(job)?;
        // Distance from the centre of the corner circle, in each direction.
        let dy = radius - (y.min(h - 1 - y) as f32 + 0.5);
        for x in (0..side).chain(w.saturating_sub(side).max(side)..w) {
            let dx = radius - (x.min(w - 1 - x) as f32 + 0.5);
            if dx <= 0.0 || dy <= 0.0 {
                continue;
            }
            let cover = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            let px = &mut out.pixels_mut()[(y * w + x) * 4..][..4];
            px[3] = (px[3] as f32 * cover + 0.5) as u8;
            if px[3] == 0 {
                px.fill(0);
            }
        }
    }
    Ok(out)
}

pub fn resize(input: &Bitmap, set: &Settings, job: &JobContext) -> Result<Bitmap, Problem> {
    let (w, h) = (input.width() as f64, input.height() as f64);
    let mut scale = set.number("percent") as f64 / 100.0;
    let limit = set.number("longest-side").round() as f64;
    if limit >= 1.0 {
        scale = scale.min(limit / w.max(h));
    }
    let side = |v: f64| (v * scale).round().max(1.0) as u64;
    let (width, height) = check_size(side(w), side(h))?;
    if (width, height) == (input.width(), input.height()) {
        return Ok(input.clone());
    }
    let whole = Rect::new(0, 0, width, height);
    let pixels = resample(input, (width, height), whole, Filter::Sharp, &|| {
        job.cancelled()
    });
    let stopped = || Problem::new("The effect was stopped", "cancelled or out of time");
    Bitmap::from_rgba(width, height, pixels.ok_or_else(stopped)?)
        .map_err(|e| Problem::new("The image could not be resized", e.to_string()))
}
