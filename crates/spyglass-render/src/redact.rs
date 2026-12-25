//! Hides pixels for good. Runs on the image itself, before anything else is drawn.
use spyglass_core::{
    document::{Annotation, Cover, Shape},
    Bitmap, Rect,
};

/// The part of a redaction that lies inside the image.
pub fn area(annotation: &Annotation, width: u32, height: u32) -> Option<Rect> {
    match annotation.shape {
        Shape::Redact { area, .. } => area.intersect(&Rect::new(0, 0, width, height)),
        _ => None,
    }
}

/// Solid covers go first and last. First, so a blur beside a cover cannot spread the covered
/// pixels. Last, so a blur cannot soften the cover.
pub fn apply(image: &mut Bitmap, annotations: &[Annotation]) {
    solid(image, annotations);
    let mut softened = false;
    for a in annotations {
        let Shape::Redact { cover, .. } = a.shape else {
            continue;
        };
        let Some(area) = area(a, image.width(), image.height()) else {
            continue;
        };
        match cover {
            Cover::Solid => continue,
            Cover::Pixelate => pixelate(image, area),
            Cover::Blur => blur(image, area),
        }
        softened = true;
    }
    if softened {
        solid(image, annotations);
    }
}

fn solid(image: &mut Bitmap, annotations: &[Annotation]) {
    for a in annotations {
        if !matches!(
            a.shape,
            Shape::Redact {
                cover: Cover::Solid,
                ..
            }
        ) {
            continue;
        }
        let Some(area) = area(a, image.width(), image.height()) else {
            continue;
        };
        // A see-through cover would hide nothing, so the colour is always opaque.
        let [r, g, b, _] = a.style.color;
        for y in area.y..area.bottom() {
            for px in row(image, area, y as u32).as_chunks_mut::<4>().0.iter_mut() {
                px.copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
}

fn row(image: &mut Bitmap, area: Rect, y: u32) -> &mut [u8] {
    let start = (y as usize * image.width() as usize + area.x as usize) * 4;
    &mut image.pixels_mut()[start..start + area.width as usize * 4]
}

/// Averages of square blocks inside `area`: premultiplied colour, 16 bits per channel.
struct Grid {
    width: usize,
    height: usize,
    cells: Vec<[u32; 4]>,
}

impl Grid {
    fn new(image: &mut Bitmap, area: Rect, block: usize) -> Self {
        let width = (area.width as usize).div_ceil(block);
        let height = (area.height as usize).div_ceil(block);
        let mut cells = Vec::with_capacity(width * height);
        for gy in 0..height {
            let rows = gy * block..((gy + 1) * block).min(area.height as usize);
            let mut sums = vec![[0u64; 5]; width];
            for y in rows {
                let line = row(image, area, area.y as u32 + y as u32);
                for (sum, part) in sums.iter_mut().zip(line.chunks(block * 4)) {
                    for px in part.as_chunks::<4>().0.iter() {
                        let alpha = px[3] as u64;
                        for c in 0..3 {
                            sum[c] += px[c] as u64 * alpha;
                        }
                        sum[3] += alpha * 255;
                        sum[4] += 1;
                    }
                }
            }
            cells.extend(
                sums.iter()
                    .map(|s| std::array::from_fn(|c| (s[c] / s[4]) as u32)),
            );
        }
        Self {
            width,
            height,
            cells,
        }
    }

    /// Averages each cell with its neighbours, three times, which is close to a Gaussian blur.
    fn soften(&mut self, radius: usize) {
        let mut scratch = self.cells.clone();
        for _ in 0..3 {
            for y in 0..self.height {
                for x in 0..self.width {
                    let at = |i: usize| self.cells[y * self.width + i.min(self.width - 1)];
                    scratch[y * self.width + x] = mean(x, radius, at);
                }
            }
            for y in 0..self.height {
                for x in 0..self.width {
                    let at = |i: usize| scratch[i.min(self.height - 1) * self.width + x];
                    self.cells[y * self.width + x] = mean(y, radius, at);
                }
            }
        }
    }

    fn cell(&self, x: usize, y: usize) -> [f32; 4] {
        let c = self.cells[y.min(self.height - 1) * self.width + x.min(self.width - 1)];
        c.map(|v| v as f32)
    }
}

fn mean(at: usize, radius: usize, get: impl Fn(usize) -> [u32; 4]) -> [u32; 4] {
    let mut sum = [0u32; 4];
    for i in 0..=radius * 2 {
        let v = get((at + i).saturating_sub(radius));
        for c in 0..4 {
            sum[c] += v[c];
        }
    }
    sum.map(|v| v / (radius as u32 * 2 + 1))
}

/// From 16-bit premultiplied to 8-bit straight alpha.
fn straight(c: [f32; 4]) -> [u8; 4] {
    if c[3] < 0.5 {
        return [0; 4];
    }
    let k = 255.0 / c[3];
    [
        (c[0] * k + 0.5) as u8,
        (c[1] * k + 0.5) as u8,
        (c[2] * k + 0.5) as u8,
        (c[3] / 255.0 + 0.5) as u8,
    ]
}

fn pixelate(image: &mut Bitmap, area: Rect) {
    let block = (area.width.min(area.height) / 3).clamp(12, 64) as usize;
    let grid = Grid::new(image, area, block);
    for y in 0..area.height as usize {
        let cells = &grid.cells[y / block * grid.width..];
        let line = row(image, area, area.y as u32 + y as u32);
        for (part, cell) in line.chunks_mut(block * 4).zip(cells) {
            let color = straight(cell.map(|v| v as f32));
            for px in part.as_chunks_mut::<4>().0.iter_mut() {
                px.copy_from_slice(&color);
            }
        }
    }
}

/// Blurs block averages instead of pixels. This is fast on large areas and keeps less detail.
fn blur(image: &mut Bitmap, area: Rect) {
    let block = (area.width.min(area.height) / 8).clamp(4, 24) as usize;
    let mut grid = Grid::new(image, area, block);
    grid.soften(2);
    let place = |i: usize| {
        let p = ((i as f32 + 0.5) / block as f32 - 0.5).max(0.0);
        (p as usize, p.fract())
    };
    let columns: Vec<_> = (0..area.width as usize).map(place).collect();
    for y in 0..area.height as usize {
        let (gy, fy) = place(y);
        let line: Vec<[f32; 4]> = (0..grid.width)
            .map(|x| mix(grid.cell(x, gy), grid.cell(x, gy + 1), fy))
            .collect();
        let out = row(image, area, area.y as u32 + y as u32);
        for (px, &(gx, fx)) in out.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
            let (a, b) = (gx.min(line.len() - 1), (gx + 1).min(line.len() - 1));
            px.copy_from_slice(&straight(mix(line[a], line[b], fx)));
        }
    }
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
}
