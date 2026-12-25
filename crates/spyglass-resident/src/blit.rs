//! Copies pictures into a window buffer (0x00RRGGBB). Everything is limited to a clip, so only
//! changed parts are drawn again.
use spyglass_core::{Bitmap, Rect};
use tiny_skia::Pixmap;

pub struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: u32,
    pub height: u32,
}

/// A drawn part with its place in the window, in pixels.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub x: i32,
    pub y: i32,
    pub pixmap: Pixmap,
}

impl Sprite {
    pub fn area(&self) -> Rect {
        Rect::new(self.x, self.y, self.pixmap.width(), self.pixmap.height())
    }
}

/// Share of the light that remains outside the selection, of 256.
const DIM: u32 = 136;

impl Target<'_> {
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// The window rows of `area`, already limited to `clip` and the window.
    fn rows(&mut self, area: Rect, clip: Rect, mut row: impl FnMut(i32, i32, &mut [u32])) {
        let visible = area
            .intersect(&clip)
            .and_then(|a| a.intersect(&self.bounds()));
        let Some(a) = visible else { return };
        for y in a.y..a.bottom() {
            let start = y as usize * self.width as usize + a.x as usize;
            row(a.x, y, &mut self.pixels[start..start + a.width as usize]);
        }
    }

    pub fn fill(&mut self, area: Rect, clip: Rect, color: [u8; 3], alpha: u8) {
        let solid = pack(color);
        self.rows(area, clip, |_, _, row| match alpha {
            255 => row.fill(solid),
            _ => row
                .iter_mut()
                .for_each(|p| *p = blend(*p, color, u32::from(alpha))),
        });
    }

    /// Four lines around `area`, inside it.
    pub fn outline(&mut self, area: Rect, clip: Rect, width: u32, color: [u8; 3], alpha: u8) {
        for side in sides(area, width) {
            self.fill(side, clip, color, alpha);
        }
    }

    pub fn sprite(&mut self, sprite: &Sprite, clip: Rect) {
        let (width, pixels) = (sprite.pixmap.width() as usize, sprite.pixmap.pixels());
        self.rows(sprite.area(), clip, |x, y, row| {
            let start = (y - sprite.y) as usize * width + (x - sprite.x) as usize;
            for (target, s) in row.iter_mut().zip(&pixels[start..]) {
                let rest = 255 - u32::from(s.alpha());
                *target = match rest {
                    0 => pack([s.red(), s.green(), s.blue()]),
                    255 => continue,
                    _ => {
                        let [r, g, b] = unpack(*target).map(|c| (u32::from(c) * rest + 127) / 255);
                        // Premultiplied, so the sum stays below 256.
                        (r + u32::from(s.red())) << 16
                            | (g + u32::from(s.green())) << 8
                            | (b + u32::from(s.blue()))
                    }
                };
            }
        });
    }

    /// The frozen picture, dimmed outside `bright`. `origin` is the picture pixel at the upper left
    /// corner of the window.
    pub fn picture(
        &mut self,
        image: &Bitmap,
        origin: (i32, i32),
        bright: Option<Rect>,
        clip: Rect,
    ) {
        let (width, height) = (image.width() as i32, image.height() as i32);
        let source = image.pixels();
        let bright = bright.unwrap_or_default();
        self.rows(self.bounds(), clip, |x, y, row| {
            let (sx, sy) = (x + origin.0, y + origin.1);
            if sy < 0 || sy >= height || sx < 0 || sx + row.len() as i32 > width {
                // A monitor larger than the picture. This does not happen with a healthy backend.
                return row.fill(0);
            }
            let start = (sy as usize * width as usize + sx as usize) * 4;
            let pixels = &source[start..start + row.len() * 4];
            // Whole runs without a question per pixel, so the compiler can do many at once.
            let line = Rect::new(x, y, row.len() as u32, 1);
            let lit = line.intersect(&bright);
            let lit = lit.map_or(0..0, |l| (l.x - x) as usize..(l.right() - x) as usize);
            for (range, dimmed) in [
                (0..lit.start, true),
                (lit.clone(), false),
                (lit.end..row.len(), true),
            ] {
                let part = pixels[range.start * 4..range.end * 4].as_chunks::<4>().0;
                let run = row[range].iter_mut().zip(part);
                match dimmed {
                    true => run.for_each(|(to, p)| *to = dim(rgb(*p))),
                    false => run.for_each(|(to, p)| *to = rgb(*p)),
                }
            }
        });
    }
}

fn rgb(p: [u8; 4]) -> u32 {
    let p = u32::from_le_bytes(p);
    (p & 0xff) << 16 | p & 0xff00 | (p >> 16) & 0xff
}

/// Red and blue in one step: there is room between them for the product.
fn dim(p: u32) -> u32 {
    let scaled = |part: u32| (((p & part) * DIM) >> 8) & part;
    scaled(0x00ff_00ff) | scaled(0x0000_ff00)
}

/// The four lines of a frame that lies inside `area`. They do not overlap.
pub fn sides(area: Rect, width: u32) -> [Rect; 4] {
    let (w, h) = (width.min(area.width), width.min(area.height));
    // A small area has less than two full lines.
    let (right, bottom) = (w.min(area.width - w), h.min(area.height - h));
    let middle = area.height - h - bottom;
    let below = area.y + h as i32;
    [
        Rect::new(area.x, area.y, area.width, h),
        Rect::new(area.x, area.bottom() - bottom as i32, area.width, bottom),
        Rect::new(area.x, below, w, middle),
        Rect::new(area.right() - right as i32, below, right, middle),
    ]
}

/// The parts of `area` outside `hole`.
pub fn without(area: Rect, hole: Rect) -> Vec<Rect> {
    let Some(h) = area.intersect(&hole) else {
        return vec![area];
    };
    let size = |from: i32, to: i32| from.abs_diff(to);
    [
        Rect::new(area.x, area.y, area.width, size(area.y, h.y)),
        Rect::new(
            area.x,
            h.bottom(),
            area.width,
            size(h.bottom(), area.bottom()),
        ),
        Rect::new(area.x, h.y, size(area.x, h.x), h.height),
        Rect::new(h.right(), h.y, size(h.right(), area.right()), h.height),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

pub fn grow(r: Rect, by: u32) -> Rect {
    let d = by as i32;
    Rect::new(r.x - d, r.y - d, r.width + 2 * by, r.height + 2 * by)
}

fn pack([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}
fn unpack(p: u32) -> [u8; 3] {
    [(p >> 16) as u8, (p >> 8) as u8, p as u8]
}
fn blend(back: u32, color: [u8; 3], alpha: u32) -> u32 {
    let b = unpack(back);
    pack(std::array::from_fn(|i| {
        ((u32::from(color[i]) * alpha + u32::from(b[i]) * (255 - alpha) + 127) / 255) as u8
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_and_its_inside_cover_the_area_once() {
        for (w, h) in [(9, 7), (4, 4), (3, 3), (1, 1), (2, 9)] {
            let area = Rect::new(-3, 5, w, h);
            let mut hits = vec![0; (w * h) as usize];
            for s in sides(area, 2) {
                for y in s.y..s.bottom() {
                    for x in s.x..s.right() {
                        hits[((y - 5) as u32 * w + (x + 3) as u32) as usize] += 1;
                    }
                }
            }
            assert!(hits.iter().all(|n| *n <= 1), "{w} x {h}");
        }
    }

    #[test]
    fn without_leaves_exactly_the_rest() {
        let area = Rect::new(0, 0, 10, 10);
        let rest: u32 = without(area, Rect::new(2, 3, 4, 5))
            .iter()
            .map(|r| r.width * r.height)
            .sum();
        assert_eq!(rest, 80);
        assert!(without(area, Rect::new(-1, -1, 20, 20)).is_empty());
        assert_eq!(without(area, Rect::new(50, 0, 5, 5)), [area]);
    }

    #[test]
    fn the_picture_is_dim_outside_the_selection_and_exact_inside() {
        let mut image = Bitmap::new(6, 3);
        for (i, p) in image.pixels_mut().as_chunks_mut().0.iter_mut().enumerate() {
            *p = [i as u8 * 10, 255, 200 - i as u8, 255];
        }
        for bright in [
            Rect::new(1, 0, 3, 2),
            Rect::new(-9, -9, 50, 50),
            Rect::default(),
        ] {
            let mut pixels = vec![0u32; 12];
            let mut t = Target {
                pixels: &mut pixels,
                width: 4,
                height: 3,
            };
            // The window shows the picture from column 2.
            t.picture(&image, (2, 0), Some(bright), Rect::new(0, 0, 4, 3));
            for (i, got) in pixels.iter().enumerate() {
                let (x, y) = (i as i32 % 4, i as i32 / 4);
                let [r, g, b, _] = image.pixel(x as u32 + 2, y as u32).unwrap();
                let less = |v: u8| (u32::from(v) * DIM / 256) as u8;
                let expected = match bright.contains(x, y) {
                    true => [r, g, b],
                    false => [less(r), less(g), less(b)],
                };
                assert_eq!(unpack(*got), expected, "{x} {y}");
            }
        }
    }

    #[test]
    fn drawing_stays_inside_the_clip() {
        let mut pixels = vec![0u32; 100];
        let mut t = Target {
            pixels: &mut pixels,
            width: 10,
            height: 10,
        };
        t.fill(
            Rect::new(-5, -5, 50, 50),
            Rect::new(2, 2, 3, 3),
            [255, 0, 0],
            255,
        );
        assert_eq!(pixels.iter().filter(|p| **p == 0xFF0000).count(), 9);
    }
}
