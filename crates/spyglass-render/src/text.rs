//! Text layout with the fonts of the system.
//!
//! Glyphs become outlines, so text scales with the preview and can have a contrast edge.
use crate::geom::{size as usable, Frame};
use cosmic_text::{
    Attrs, Buffer, CacheKey, Command, Family, FontSystem, Metrics, Shaping, SwashCache,
    SwashContent, Weight, Wrap,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tiny_skia::{IntSize, Path, PathBuilder, Pixmap, Rect as SkRect, Transform};

const LINE_HEIGHT: f32 = 1.25;
/// Layouts kept for reuse. Dragging a label must not shape its text on every frame.
const KEPT: usize = 48;
/// Tried in order. The first one that is installed is used.
const FAMILIES: [&str; 9] = [
    "Segoe UI",
    "Inter",
    "SF Pro Text",
    "Helvetica Neue",
    "Noto Sans",
    "Ubuntu",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSize {
    pub width: f32,
    pub height: f32,
}

/// Text placed with its top-left corner at 0,0.
pub struct Layout {
    pub size: TextSize,
    pub path: Option<Path>,
    /// Colour glyphs, such as emoji.
    pub images: Vec<(Pixmap, f32, f32)>,
}

impl Layout {
    /// The box around the visible ink, which differs from the line box.
    pub fn ink(&self) -> Frame {
        let mut frame = Frame {
            left: 0.0,
            top: 0.0,
            right: self.size.width,
            bottom: self.size.height,
        };
        if let Some(b) = self.path.as_ref().map(Path::bounds) {
            frame = frame.union(Frame {
                left: b.left(),
                top: b.top(),
                right: b.right(),
                bottom: b.bottom(),
            });
        }
        for (image, x, y) in &self.images {
            frame = frame.union(Frame {
                left: *x,
                top: *y,
                right: x + image.width() as f32,
                bottom: y + image.height() as f32,
            });
        }
        frame
    }
}

struct Engine {
    fonts: FontSystem,
    glyphs: SwashCache,
    family: Option<String>,
    kept: Vec<(String, u32, Arc<Layout>)>,
}

static ENGINE: LazyLock<Mutex<Engine>> = LazyLock::new(|| {
    let fonts = FontSystem::new();
    let installed = |name: &&str| {
        fonts
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
    };
    let family = FAMILIES
        .iter()
        .find(|n| installed(n))
        .map(|n| n.to_string());
    let family = family.or_else(|| {
        fonts
            .db()
            .faces()
            .next()
            .and_then(|f| Some(f.families.first()?.0.clone()))
    });
    Mutex::new(Engine {
        fonts,
        glyphs: SwashCache::new(),
        family,
        kept: Vec::new(),
    })
});

/// Loads the system fonts. Call it on a background thread at start-up: the first text
/// otherwise waits for it.
pub fn prepare_fonts() {
    layout("0", 16.0);
}

/// The space that text needs. Lines break only at line breaks in the text.
pub fn measure_text(text: &str, size: f32) -> TextSize {
    layout(text, size).size
}

pub fn layout(text: &str, size: f32) -> Arc<Layout> {
    let size = usable(size, 1.0, 2000.0);
    let mut engine = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let key = size.to_bits();
    if let Some(i) = engine
        .kept
        .iter()
        .position(|(t, s, _)| *s == key && t == text)
    {
        let hit = engine.kept.remove(i);
        let layout = hit.2.clone();
        engine.kept.push(hit);
        return layout;
    }
    // A damaged system font must not take the editor down with it.
    let shaped = catch_unwind(AssertUnwindSafe(|| engine.shape(text, size)))
        .ok()
        .flatten();
    let layout = Arc::new(shaped.unwrap_or_else(|| boxes(text, size)));
    if engine.kept.len() >= KEPT {
        engine.kept.remove(0);
    }
    engine.kept.push((text.to_owned(), key, layout.clone()));
    layout
}

impl Engine {
    fn shape(&mut self, text: &str, size: f32) -> Option<Layout> {
        let family = self.family.clone()?;
        let mut buffer = Buffer::new_empty(Metrics::relative(size, LINE_HEIGHT));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let attrs = Attrs::new()
            .family(Family::Name(&family))
            .weight(Weight::SEMIBOLD);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);

        let mut path = PathBuilder::new();
        let mut images = Vec::new();
        let (mut width, mut lines) = (0.0f32, 0usize);
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            lines += 1;
            for g in run.glyphs {
                let x = g.x + g.x_offset * g.font_size;
                let y = run.line_y + g.y - g.y_offset * g.font_size;
                let mut flags = g.cache_key_flags;
                flags.insert(cosmic_text::CacheKeyFlags::DISABLE_HINTING);
                let (key, ..) = CacheKey::new(
                    g.font_id,
                    g.glyph_id,
                    g.font_size,
                    (0.0, 0.0),
                    g.font_weight,
                    flags,
                );
                let plain = run.text.get(g.start..g.end).is_some_and(|t| t.is_ascii());
                if !plain {
                    if let Some(image) = self.color_glyph(key) {
                        let (pixmap, left, top) = image;
                        images.push((pixmap, x + left, y - top));
                        continue;
                    }
                }
                if let Some(commands) = self
                    .glyphs
                    .get_outline_commands_uncached(&mut self.fonts, key)
                {
                    trace(&mut path, &commands, x, y);
                }
            }
        }
        let height = lines.max(1) as f32 * size * LINE_HEIGHT;
        Some(Layout {
            size: TextSize { width, height },
            path: path.finish(),
            images,
        })
    }

    fn color_glyph(&mut self, key: CacheKey) -> Option<(Pixmap, f32, f32)> {
        let image = self.glyphs.get_image_uncached(&mut self.fonts, key)?;
        if image.content != SwashContent::Color {
            return None;
        }
        let mut data = image.data;
        for px in data.as_chunks_mut::<4>().0.iter_mut() {
            let a = px[3] as u32;
            for c in &mut px[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        let size = IntSize::from_wh(image.placement.width, image.placement.height)?;
        let pixmap = Pixmap::from_vec(data, size)?;
        Some((
            pixmap,
            image.placement.left as f32,
            image.placement.top as f32,
        ))
    }
}

/// Font outlines point up, images point down.
fn trace(path: &mut PathBuilder, commands: &[Command], x: f32, y: f32) {
    for command in commands {
        match command {
            Command::MoveTo(p) => path.move_to(x + p.x, y - p.y),
            Command::LineTo(p) => path.line_to(x + p.x, y - p.y),
            Command::QuadTo(c, p) => path.quad_to(x + c.x, y - c.y, x + p.x, y - p.y),
            Command::CurveTo(a, b, p) => {
                path.cubic_to(x + a.x, y - a.y, x + b.x, y - b.y, x + p.x, y - p.y)
            }
            Command::Close => path.close(),
        }
    }
}

/// Without a usable font each letter becomes a small box, so the text is not silently lost.
fn boxes(text: &str, size: f32) -> Layout {
    let mut path = PathBuilder::new();
    let step = size * 0.6;
    let (mut columns, mut lines) = (0usize, 0usize);
    for (row, line) in text.split('\n').enumerate() {
        lines = row + 1;
        for (column, c) in line.chars().enumerate() {
            columns = columns.max(column + 1);
            let (x, y) = (column as f32 * step, row as f32 * size * LINE_HEIGHT);
            let shape = SkRect::from_xywh(x + size * 0.08, y + size * 0.3, step * 0.75, size * 0.7);
            if let Some(shape) = shape.filter(|_| !c.is_whitespace()) {
                path.push_rect(shape);
            }
        }
    }
    let size = TextSize {
        width: columns as f32 * step,
        height: lines.max(1) as f32 * size * LINE_HEIGHT,
    };
    Layout {
        size,
        path: path.finish(),
        images: Vec::new(),
    }
}

/// The text outline so that the ink is centred on 0,0. For badge numbers.
pub fn centered(text: &str, size: f32) -> Option<Path> {
    let path = layout(text, size).path.clone()?;
    let b = path.bounds();
    let (x, y) = ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
    path.transform(Transform::from_translate(-x, -y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_stand_in_for_missing_fonts() {
        let l = boxes("ab c\nd", 20.0);
        assert_eq!(
            l.size,
            TextSize {
                width: 48.0,
                height: 50.0
            }
        );
        assert!(l.path.is_some());
        assert!(boxes("", 20.0).path.is_none());
    }

    #[test]
    fn badge_numbers_are_centred_on_their_ink() {
        let b = centered("7", 40.0).unwrap().bounds();
        assert!((b.left() + b.right()).abs() < 0.01 && (b.top() + b.bottom()).abs() < 0.01);
    }
}
