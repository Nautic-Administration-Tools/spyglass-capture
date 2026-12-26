//! Text layout with the fonts of the system.
//!
//! Glyphs become outlines, so text scales with the preview and can have a contrast edge.
use crate::geom::{size as usable, Frame};
use cosmic_text::{
    fontdb, Attrs, Buffer, CacheKey, Command, Family, FontSystem, Metrics, Shaping, SwashCache,
    SwashContent, Weight, Wrap,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex, Once, OnceLock, PoisonError};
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
    /// It has only a few fonts, so it leaves text with other letters to the engine with all.
    partial: bool,
}

/// With all fonts of the system. The first search through them can take many seconds.
static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
/// With only the font that Windows brings for normal text, for as long as that search takes.
static QUICK: LazyLock<Option<Mutex<Engine>>> = LazyLock::new(|| {
    let folder = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
    let mut db = fontdb::Database::new();
    for file in ["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"] {
        // All of them, or the same text could look different later.
        db.load_font_file(folder.join(file)).ok()?;
    }
    let fonts = FontSystem::new_with_locale_and_db("en-US".into(), db);
    Some(Mutex::new(Engine::new(fonts, true)))
});

fn all_fonts() -> &'static Mutex<Engine> {
    ENGINE.get_or_init(|| Mutex::new(Engine::new(FontSystem::new(), false)))
}

/// Loads the system fonts. That takes long with many fonts, and the first text waits for it.
pub fn prepare_fonts() {
    all_fonts();
    layout("0", 16.0);
}

/// Loads the system fonts on a thread of its own, once. A picture without text does not wait.
pub fn prepare_fonts_early() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // Without the thread the first text loads them itself.
        let _ = std::thread::Builder::new()
            .name("fonts".into())
            .spawn(prepare_fonts);
    });
}

/// The space that text needs. Lines break only at line breaks in the text.
pub fn measure_text(text: &str, size: f32) -> TextSize {
    layout(text, size).size
}

pub fn layout(text: &str, size: f32) -> Arc<Layout> {
    let size = usable(size, 1.0, 2000.0);
    let lock =
        |engine: &'static Mutex<Engine>| engine.lock().unwrap_or_else(PoisonError::into_inner);
    if ENGINE.get().is_none() {
        let quick = QUICK.as_ref().and_then(|e| lock(e).layout(text, size));
        if let Some(layout) = quick {
            return layout;
        }
    }
    let layout = lock(all_fonts()).layout(text, size);
    layout.unwrap_or_else(|| Arc::new(boxes(text, size)))
}

impl Engine {
    fn new(fonts: FontSystem, partial: bool) -> Self {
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
        Self {
            fonts,
            glyphs: SwashCache::new(),
            family,
            kept: Vec::new(),
            partial,
        }
    }

    /// `None` when a few fonts are not enough for this text.
    fn layout(&mut self, text: &str, size: f32) -> Option<Arc<Layout>> {
        let key = size.to_bits();
        if let Some(i) = self
            .kept
            .iter()
            .position(|(t, s, _)| *s == key && t == text)
        {
            let hit = self.kept.remove(i);
            let layout = hit.2.clone();
            self.kept.push(hit);
            return Some(layout);
        }
        // A damaged system font must not take the editor down with it.
        let shaped = catch_unwind(AssertUnwindSafe(|| self.shape(text, size)))
            .ok()
            .flatten();
        let layout = match shaped {
            Some(layout) => layout,
            None if self.partial => return None,
            None => boxes(text, size),
        };
        let layout = Arc::new(layout);
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push((text.to_owned(), key, layout.clone()));
        Some(layout)
    }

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
            if self.partial && run.glyphs.iter().any(|g| g.glyph_id == 0) {
                return None;
            }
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

    /// Text that is added while the search through all fonts runs must not change afterwards.
    #[cfg(windows)]
    #[test]
    fn a_few_fonts_give_the_same_text_as_all_of_them() {
        let mut quick = QUICK.as_ref().unwrap().lock().unwrap();
        let mut all = all_fonts().lock().unwrap();
        for text in ["0", "Check this value\nbefore Friday", "Één café: 5 €", ""] {
            let (a, b) = (quick.layout(text, 32.0), all.layout(text, 32.0));
            let (a, b) = (a.expect(text), b.unwrap());
            assert_eq!((a.size, &a.path), (b.size, &b.path), "{text}");
        }
        // Emoji and other scripts are in other fonts.
        for text in ["Done \u{1f600}", "\u{4e2d}\u{6587}"] {
            assert!(quick.layout(text, 32.0).is_none(), "{text}");
            assert!(all.layout(text, 32.0).is_some());
        }
    }

    #[test]
    fn badge_numbers_are_centred_on_their_ink() {
        let b = centered("7", 40.0).unwrap().bounds();
        assert!((b.left() + b.right()).abs() < 0.01 && (b.top() + b.bottom()).abs() < 0.01);
    }
}
