//! The picture in the editor. It keeps the image with redactions and redraws only what changed.
use crate::geom::{union, Frame};
use crate::paint::{self, Drawing, View};
use crate::redact;
use crate::resample::{resample, Filter};
use crate::shapes;
use spyglass_core::{
    document::{Annotation, Document, Shape},
    Bitmap, Rect,
};
use std::collections::HashMap;

const MARGIN: f32 = 12.0;
/// Small enough to skip most of the image for a thin diagonal shape.
const TILE: usize = 256;

/// Create it once per open image, and call [`Preview::update`] after each change.
///
/// The crop is not applied: the editor shows the whole image and dims the part outside.
pub struct Preview {
    scale: f32,
    /// The full-size image with redactions. Unscaled previews also draw from it.
    covered: Bitmap,
    /// The same at preview size. `None` when the scale is 1.
    small: Option<Bitmap>,
    frame: Bitmap,
    drawn: Vec<Annotation>,
    /// The outlines for `drawn`, in the same order.
    drawings: Vec<Drawing>,
}

impl Preview {
    /// Fits the image inside `max_width` x `max_height` physical pixels. It is never enlarged.
    pub fn new(original: &Bitmap, document: &Document, max_width: u32, max_height: u32) -> Self {
        let (w, h) = (original.width(), original.height());
        let fit = (max_width.max(1) as f32 / w.max(1) as f32)
            .min(max_height.max(1) as f32 / h.max(1) as f32);
        let mut covered = original.clone();
        redact::apply(&mut covered, &document.annotations);
        let (scale, small) = if fit < 1.0 {
            let side = |v: u32| ((v as f32 * fit).round() as u32).max(1);
            let (sw, sh) = (side(w), side(h));
            let mut small = Bitmap::new(sw, sh);
            shrink(&covered, &mut small, Rect::new(0, 0, sw, sh));
            (fit, Some(small))
        } else {
            (1.0, None)
        };
        let frame = small.as_ref().unwrap_or(&covered).clone();
        let mut preview = Self {
            scale,
            covered,
            small,
            frame,
            drawn: Vec::new(),
            drawings: Vec::new(),
        };
        preview.remember(document);
        preview.redraw(preview.whole(), None, &[]);
        preview
    }

    /// The current picture.
    pub fn frame(&self) -> &Bitmap {
        &self.frame
    }

    /// Preview pixels per image pixel, at most 1.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Brings the picture up to date. Returns the changed part in preview pixels, for a partial
    /// texture upload, or `None` when nothing changed. `original` must be the same image.
    pub fn update(&mut self, original: &Bitmap, document: &Document) -> Option<Rect> {
        if self.drawn == document.annotations {
            return None;
        }
        let changed: Vec<Annotation> = changes(&self.drawn, &document.annotations)
            .into_iter()
            .cloned()
            .collect();
        let (w, h) = (self.covered.width(), self.covered.height());
        let covers = changed
            .iter()
            .filter_map(|a| redact::area(a, w, h))
            .reduce(union);
        let shapes = changed
            .iter()
            .filter(|a| !matches!(a.shape, Shape::Redact { .. }))
            .filter_map(|a| View::touched(a, self.scale))
            .reduce(union);
        self.remember(document);
        let recovered = covers.and_then(|area| self.recover(original, document, area));
        let dirty = match (shapes, recovered) {
            (Some(a), Some(b)) => Some(union(a, b)),
            (a, b) => a.or(b),
        };
        let dirty = dirty?.intersect(&self.whole())?;
        self.redraw(dirty, recovered, &changed);
        Some(dirty)
    }

    /// Takes over the annotations. Outlines of unchanged shapes are kept.
    fn remember(&mut self, document: &Document) {
        let old = std::mem::take(&mut self.drawn)
            .into_iter()
            .zip(self.drawings.drain(..));
        let mut old: HashMap<u64, _> = old.map(|(a, d)| (a.id, (a, d))).collect();
        let drawings = document
            .annotations
            .iter()
            .map(|a| match old.remove(&a.id) {
                Some((same, drawing)) if same == *a => drawing,
                _ => Drawing::new(a, self.scale),
            });
        self.drawings = drawings.collect();
        self.drawn.clone_from(&document.annotations);
    }

    fn whole(&self) -> Rect {
        Rect::new(0, 0, self.frame.width(), self.frame.height())
    }

    /// Restores the original in `area` and applies the redactions again.
    fn recover(&mut self, original: &Bitmap, document: &Document, area: Rect) -> Option<Rect> {
        let (w, h) = (self.covered.width(), self.covered.height());
        if (original.width(), original.height()) != (w, h) {
            debug_assert!(false, "Preview::update needs the image it was created with");
            return None;
        }
        // A redaction works on its whole area, so the restored area must hold all of each one.
        let covers: Vec<(Rect, &Annotation)> = document
            .annotations
            .iter()
            .filter_map(|a| redact::area(a, w, h).map(|r| (r, a)))
            .collect();
        let mut area = area;
        loop {
            let grown = covers
                .iter()
                .filter(|(r, _)| r.intersect(&area).is_some())
                .fold(area, |all, (r, _)| union(all, *r));
            if grown == area {
                break;
            }
            area = grown;
        }
        copy(original, &mut self.covered, area);
        let again: Vec<Annotation> = covers
            .into_iter()
            .filter(|(r, _)| r.intersect(&area).is_some())
            .map(|(_, a)| a.clone())
            .collect();
        redact::apply(&mut self.covered, &again);
        let Some(small) = &mut self.small else {
            return Some(area);
        };
        // Two extra pixels, because the filter also reads around each pixel.
        let part = Frame::from_rect(area).scaled(self.scale).grow(2.0).outer();
        let part = part.intersect(&Rect::new(0, 0, small.width(), small.height()))?;
        shrink(&self.covered, small, part);
        Some(part)
    }

    fn redraw(&mut self, dirty: Rect, recovered: Option<Rect>, changed: &[Annotation]) {
        if dirty.is_empty() {
            return;
        }
        let base = self.small.as_ref().unwrap_or(&self.covered);
        let whole = Rect::new(0, 0, base.width(), base.height());
        if dirty == whole {
            self.frame.pixels_mut().copy_from_slice(base.pixels());
            let view = View {
                area: whole,
                scale: self.scale,
            };
            paint::draw(self.frame.pixels_mut(), view, &self.drawings);
            return;
        }
        let tiles = tiles(dirty, |tile| {
            let part = View {
                area: tile,
                scale: self.scale,
            }
            .part();
            recovered.is_some_and(|r| r.intersect(&tile).is_some())
                || changed.iter().any(|a| shapes::touches(a, part))
        });
        let (drawn, drawings, scale) = (&self.drawn, &self.drawings, self.scale);
        let draw = |tile: &Rect| {
            let part = View {
                area: margin(*tile, whole),
                scale,
            }
            .part();
            let near = drawn
                .iter()
                .zip(drawings)
                .filter(|(a, _)| shapes::touches(a, part));
            (*tile, draw_tile(base, near.map(|(_, d)| d), scale, *tile))
        };
        let threads = if tiles.len() < 6 {
            1
        } else {
            std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 8))
        };
        let done: Vec<(Rect, Vec<u8>)> = if threads == 1 {
            tiles.iter().map(draw).collect()
        } else {
            std::thread::scope(|scope| {
                let share = |i| tiles.iter().skip(i).step_by(threads);
                let handles: Vec<_> = (0..threads)
                    .map(|i| scope.spawn(move || share(i).map(draw).collect::<Vec<_>>()))
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect()
            })
        };
        for (tile, pixels) in done {
            put(&pixels, &mut self.frame, tile);
        }
    }
}

/// The tiles of `area` that need work.
fn tiles(area: Rect, needed: impl Fn(Rect) -> bool) -> Vec<Rect> {
    let mut out = Vec::new();
    for y in (area.y..area.bottom()).step_by(TILE) {
        for x in (area.x..area.right()).step_by(TILE) {
            let tile = Rect::new(x, y, TILE as u32, TILE as u32).intersect(&area);
            out.extend(tile.filter(|t| needed(*t)));
        }
    }
    out
}

/// The rasteriser cuts curves at the edge of its target, which changes a few edge pixels
/// there. A margin that is drawn and then left out keeps the seam invisible.
fn margin(tile: Rect, whole: Rect) -> Rect {
    Frame::from_rect(tile)
        .grow(MARGIN)
        .outer()
        .intersect(&whole)
        .unwrap_or(tile)
}

fn draw_tile<'a>(
    base: &Bitmap,
    drawings: impl Iterator<Item = &'a Drawing>,
    scale: f32,
    tile: Rect,
) -> Vec<u8> {
    let wide = margin(tile, Rect::new(0, 0, base.width(), base.height()));
    let Some(part) = base.crop(wide) else {
        return Vec::new();
    };
    let mut pixels = part.into_pixels();
    paint::draw(&mut pixels, View { area: wide, scale }, drawings);
    let (row, skip) = (wide.width as usize * 4, (tile.x - wide.x) as usize * 4);
    let inner = tile.width as usize * 4;
    let mut out = Vec::with_capacity(inner * tile.height as usize);
    for line in pixels
        .chunks_exact(row)
        .skip((tile.y - wide.y) as usize)
        .take(tile.height as usize)
    {
        out.extend_from_slice(&line[skip..skip + inner]);
    }
    out
}

fn shrink(from: &Bitmap, to: &mut Bitmap, part: Rect) {
    let size = (to.width(), to.height());
    if let Some(pixels) = resample(from, size, part, Filter::Smooth, &|| false) {
        put(&pixels, to, part);
    }
}

fn put(pixels: &[u8], to: &mut Bitmap, part: Rect) {
    let (width, row) = (to.width() as usize, part.width as usize * 4);
    for (line, y) in pixels.chunks_exact(row.max(4)).zip(part.y as usize..) {
        let start = (y * width + part.x as usize) * 4;
        to.pixels_mut()[start..start + row].copy_from_slice(line);
    }
}

fn copy(from: &Bitmap, to: &mut Bitmap, part: Rect) {
    let (width, row) = (to.width() as usize, part.width as usize * 4);
    for y in part.y as usize..part.bottom() as usize {
        let start = (y * width + part.x as usize) * 4;
        to.pixels_mut()[start..start + row].copy_from_slice(&from.pixels()[start..start + row]);
    }
}

/// Every shape that was added, removed or changed, in its old and its new form.
fn changes<'a>(old: &'a [Annotation], new: &'a [Annotation]) -> Vec<&'a Annotation> {
    let ids = |list: &'a [Annotation]| -> HashMap<u64, &'a Annotation> {
        list.iter().map(|a| (a.id, a)).collect()
    };
    let (before, after) = (ids(old), ids(new));
    let order = |list: &[Annotation], other: &HashMap<u64, &Annotation>| -> Vec<u64> {
        list.iter()
            .map(|a| a.id)
            .filter(|id| other.contains_key(id))
            .collect()
    };
    let unique = before.len() == old.len() && after.len() == new.len();
    if !unique || order(old, &after) != order(new, &before) {
        return old.iter().chain(new).collect();
    }
    let differs = |a: &&Annotation, other: &HashMap<u64, &Annotation>| {
        other.get(&a.id).is_none_or(|b| b != a)
    };
    old.iter()
        .filter(|a| differs(a, &after))
        .chain(new.iter().filter(|a| differs(a, &before)))
        .collect()
}
