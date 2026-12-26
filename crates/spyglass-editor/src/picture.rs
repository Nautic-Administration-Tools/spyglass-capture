//! The picture on the graphics card. A job draws it at the size on screen. After that only the
//! changed part is drawn again and sent.
use egui::{pos2, vec2, Color32, ColorImage, Context, Painter, TextureHandle, TextureOptions};
use spyglass_core::{
    document::Document,
    job::{Job, JobContext},
    Bitmap, Rect,
};
use spyglass_render::{prepare_fonts_early, Preview};
use std::sync::Arc;

/// A new size is drawn when zooming pauses for this many seconds.
const PAUSE: f64 = 0.12;
/// Small enough for every graphics card.
const LARGEST_TILE: usize = 4096;
/// From here on single pixels are shown as squares.
const PIXELS: f32 = 4.0;

type Size = (u32, u32);

struct Tile {
    area: Rect,
    texture: TextureHandle,
}

struct Shown {
    size: Size,
    preview: Preview,
    tiles: Vec<Tile>,
    pixels: bool,
}

/// What the job hands over. Only the upload is left for the interface.
struct Drawn {
    size: Size,
    preview: Preview,
    images: Vec<(Rect, ColorImage)>,
}

pub struct Picture {
    original: Arc<Bitmap>,
    shown: Option<Shown>,
    job: Option<(Size, Job<Drawn>)>,
    /// The size to draw next, and since when.
    wanted: Option<(Size, f64)>,
    failed: bool,
}

impl Picture {
    pub fn new(original: Arc<Bitmap>) -> Self {
        // For the first text. The picture itself does not wait for it.
        prepare_fonts_early();
        Self {
            original,
            shown: None,
            job: None,
            wanted: None,
            failed: false,
        }
    }

    pub fn original(&self) -> &Arc<Bitmap> {
        &self.original
    }

    pub fn is_ready(&self) -> bool {
        self.shown.is_some()
    }

    /// The picture is as sharp as the zoom allows.
    pub fn is_settled(&self) -> bool {
        self.shown.is_some() && self.job.is_none() && self.wanted.is_none()
    }

    pub fn has_failed(&self) -> bool {
        self.failed
    }

    /// `scale` is screen pixels per image pixel.
    pub fn update(&mut self, ctx: &Context, document: &Document, scale: f32) {
        let largest = ctx.input(|i| i.max_texture_side).min(LARGEST_TILE);
        self.receive(ctx, scale);
        self.plan(ctx, document, scale, largest);
        let Some(shown) = &mut self.shown else {
            return;
        };
        let pixels = scale >= PIXELS;
        if shown.pixels != pixels {
            shown.pixels = pixels;
            shown.preview.update(&self.original, document);
            for tile in &mut shown.tiles {
                if let Some(image) = part(shown.preview.frame(), tile.area) {
                    tile.texture.set(image, options(pixels));
                }
            }
        } else if let Some(dirty) = shown.preview.update(&self.original, document) {
            for tile in &mut shown.tiles {
                let Some(area) = tile.area.intersect(&dirty) else {
                    continue;
                };
                let at = [area.x - tile.area.x, area.y - tile.area.y].map(|v| v as usize);
                if let Some(image) = part(shown.preview.frame(), area) {
                    tile.texture.set_partial(at, image, options(pixels));
                }
            }
        }
    }

    fn receive(&mut self, ctx: &Context, scale: f32) {
        let Some((_, job)) = &self.job else { return };
        match job.poll() {
            Ok(None) => {}
            Err(_) => {
                self.job = None;
                self.failed = self.shown.is_none();
            }
            Ok(Some(drawn)) => {
                self.job = None;
                let pixels = scale >= PIXELS;
                let load = |(area, image)| Tile {
                    area,
                    texture: ctx.load_texture("picture", image, options(pixels)),
                };
                self.shown = Some(Shown {
                    size: drawn.size,
                    preview: drawn.preview,
                    tiles: drawn.images.into_iter().map(load).collect(),
                    pixels,
                });
            }
        }
    }

    fn plan(&mut self, ctx: &Context, document: &Document, scale: f32, largest: usize) {
        let side = |v: u32| ((v as f32 * scale.min(1.0)).round() as u32).max(1);
        let size = (side(self.original.width()), side(self.original.height()));
        let current = match (&self.job, &self.shown) {
            (Some((size, _)), _) => Some(*size),
            (None, shown) => shown.as_ref().map(|s| s.size),
        };
        if self.failed || current == Some(size) {
            self.wanted = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        if self.wanted.is_none_or(|(s, _)| s != size) {
            self.wanted = Some((size, now));
        }
        let since = self.wanted.map_or(now, |(_, since)| since);
        let wait = PAUSE - (now - since);
        if self.shown.is_some() && wait > 0.0 {
            ctx.request_repaint_after_secs(wait as f32);
            return;
        }
        self.wanted = None;
        let (original, document, ctx) = (self.original.clone(), document.clone(), ctx.clone());
        let work = move |_: &JobContext| {
            let preview = Preview::new(&original, &document, size.0, size.1);
            let (w, h) = (preview.frame().width(), preview.frame().height());
            let images = tiles(w, h, largest.max(256) as u32)
                .into_iter()
                .filter_map(|area| Some((area, part(preview.frame(), area)?)));
            Drawn {
                size,
                images: images.collect(),
                preview,
            }
        };
        let wake = move || ctx.request_repaint();
        // Replacing an older job cancels it.
        self.job = Some((size, Job::start(JobContext::default(), wake, work)));
    }

    /// Draws with the corner of the image at `x`, `y` in screen pixels.
    pub fn paint(&self, painter: &Painter, x: f32, y: f32, scale: f32) {
        let Some(shown) = &self.shown else { return };
        let ppp = painter.pixels_per_point();
        let frame = shown.preview.frame();
        // Exactly one pixel per pixel when the sizes agree, so nothing is blurred.
        let width = self.original.width() as f32 * scale;
        let grow = if (width - frame.width() as f32).abs() < 1.0 {
            1.0
        } else {
            width / frame.width().max(1) as f32
        };
        for tile in &shown.tiles {
            let a = tile.area;
            let min = pos2(x + a.x as f32 * grow, y + a.y as f32 * grow) / ppp;
            let size = vec2(a.width as f32, a.height as f32) * grow / ppp;
            let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let area = egui::Rect::from_min_size(min, size);
            painter.image(tile.texture.id(), area, uv, Color32::WHITE);
        }
    }
}

fn options(pixels: bool) -> TextureOptions {
    if pixels {
        TextureOptions::NEAREST
    } else {
        TextureOptions::LINEAR
    }
}

fn part(frame: &Bitmap, area: Rect) -> Option<ColorImage> {
    let part = frame.crop(area)?;
    let size = [part.width() as usize, part.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, part.pixels()))
}

fn tiles(width: u32, height: u32, side: u32) -> Vec<Rect> {
    let rows = (0..height).step_by(side as usize);
    rows.flat_map(|y| {
        (0..width).step_by(side as usize).map(move |x| {
            Rect::new(
                x as i32,
                y as i32,
                side.min(width - x),
                side.min(height - y),
            )
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_a_long_picture_once() {
        let all = tiles(1200, 9000, 4096);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2], Rect::new(0, 8192, 1200, 808));
        let covered: u64 = tiles(5000, 5000, 4096)
            .iter()
            .map(|t| u64::from(t.width) * u64::from(t.height))
            .sum();
        assert_eq!(covered, 25_000_000);
    }
}
