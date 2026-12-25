//! Draws annotations into rows of pixels. The export and the preview both end up here.
use crate::geom::{clean, size, Frame};
use crate::shapes::{self, WHITE};
use crate::text::{self, Layout};
use spyglass_core::{
    document::{Annotation, Color, Shape},
    Point, Rect,
};
use std::sync::Arc;
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, PixmapMut, PixmapPaint,
    Stroke, Transform,
};

/// Which part of the scaled image the pixels hold.
#[derive(Clone, Copy)]
pub struct View {
    pub area: Rect,
    /// Output pixels per image pixel.
    pub scale: f32,
}

impl View {
    pub fn whole(width: u32, height: u32) -> Self {
        Self {
            area: Rect::new(0, 0, width, height),
            scale: 1.0,
        }
    }
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
            .post_translate(-self.area.x as f32, -self.area.y as f32)
    }
    /// The part of the image that these pixels show, with room for smooth edges.
    pub fn part(&self) -> Frame {
        Frame::from_rect(self.area)
            .grow(1.0)
            .scaled(1.0 / self.scale)
    }
    /// The output pixels that a shape may change.
    pub fn touched(annotation: &Annotation, scale: f32) -> Option<Rect> {
        shapes::ink(annotation).map(|f| f.scaled(scale).grow(1.0).outer())
    }
}

/// Width in parts of the reach, and opacity, of the lines that form a shadow. A large shadow
/// needs more lines, or the steps between them show.
const SMALL_SHADOW: [(f32, u8); 4] = [(1.7, 8), (1.2, 12), (0.75, 15), (0.3, 20)];
const LARGE_SHADOW: [(f32, u8); 7] = [
    (1.8, 3),
    (1.55, 4),
    (1.3, 5),
    (1.05, 7),
    (0.8, 9),
    (0.5, 12),
    (0.2, 14),
];

/// One layer of a shape, in image pixels.
enum Layer {
    Fill(Path, Color),
    /// The colour glyphs of a text.
    Glyphs(Arc<Layout>, Point, f32),
    Marker(Rect, Color),
}

/// A shape worked out into plain fills. Finding the outline of a long line costs more than
/// filling it, so the preview keeps these and draws them again for each tile.
pub struct Drawing {
    layers: Vec<Layer>,
    /// Output pixels per image pixel, for the smoothness of curves.
    scale: f32,
}

impl Drawing {
    pub fn new(a: &Annotation, scale: f32) -> Self {
        let mut drawing = Self {
            layers: Vec::new(),
            scale,
        };
        drawing.annotation(a);
        drawing
    }

    /// Text with a contrast edge, for the watermark effect.
    pub fn label(content: Arc<Layout>, at: Point, size: f32, color: Color) -> Self {
        let mut drawing = Self {
            layers: Vec::new(),
            scale: 1.0,
        };
        drawing.text(content, at, size, color);
        drawing
    }

    fn annotation(&mut self, a: &Annotation) {
        let (color, width) = (a.style.color, shapes::line_width(a));
        match &a.shape {
            Shape::Arrow { from, to } => self.arrow(shapes::arrow(*from, *to, width), color, width),
            Shape::Line { from, to } => self.outline(shapes::line(*from, *to), color, width),
            Shape::Pen { points } => self.outline(shapes::pen(points), color, width),
            Shape::Box { area, filled } => {
                let path = shapes::rounded(Frame::from_rect(*area), 2.0 + width);
                self.closed(path, color, width, *filled);
            }
            Shape::Ellipse { area, filled } => {
                self.closed(
                    shapes::ellipse(Frame::from_rect(*area)),
                    color,
                    width,
                    *filled,
                );
            }
            Shape::Highlight { area } => self.layers.push(Layer::Marker(*area, color)),
            Shape::Text { at, text, size: s } => {
                if let Some(at) = clean(*at) {
                    self.text(text::layout(text, *s), at, size(*s, 1.0, 2000.0), color);
                }
            }
            Shape::Step { at, number, radius } => {
                if let Some(at) = clean(*at) {
                    self.step(at, *number, shapes::step_radius(*radius), color);
                }
            }
            // Redactions change the image itself, before anything is drawn.
            Shape::Redact { .. } => {}
        }
    }

    fn fill(&mut self, path: Path, color: Color) {
        self.layers.push(Layer::Fill(path, color));
    }

    fn stroke(&mut self, path: &Path, color: Color, width: f32) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = path.stroke(&stroke, self.scale) {
            self.fill(path, color);
        }
    }

    /// Faint wider lines, a little lower than the shape. It lifts the shape off a busy
    /// screenshot. A see-through colour gets none, because the shadow would show inside it.
    fn shadow(&mut self, path: &Path, color: Color, covered: f32, width: f32) {
        if color[3] < 255 {
            return;
        }
        let reach = shapes::shadow_reach(width);
        let lower = Transform::from_translate(0.0, reach * 0.5);
        let Some(path) = path.clone().transform(lower) else {
            return;
        };
        let rings: &[(f32, u8)] = if reach * self.scale > 3.0 {
            &LARGE_SHADOW
        } else {
            &SMALL_SHADOW
        };
        for &(part, alpha) in rings {
            self.stroke(&path, [8, 14, 26, alpha], covered + reach * part * 2.0);
        }
    }

    fn outline(&mut self, path: Option<Path>, color: Color, width: f32) {
        if let Some(path) = path {
            self.shadow(&path, color, width, width);
            self.stroke(&path, color, width);
        }
    }

    fn closed(&mut self, path: Option<Path>, color: Color, width: f32, filled: bool) {
        match path {
            Some(path) if filled => {
                self.shadow(&path, color, 0.0, width);
                self.fill(path, color);
            }
            path => self.outline(path, color, width),
        }
    }

    fn arrow(&mut self, arrow: Option<shapes::Arrow>, color: Color, width: f32) {
        let Some(arrow) = arrow else { return };
        let Some(path) = shapes::polygon(&arrow.corners) else {
            return;
        };
        self.shadow(&path, color, arrow.rounding, width);
        // A see-through colour would show the overlap, so it keeps sharp corners.
        if color[3] == 255 {
            self.stroke(&path, color, arrow.rounding);
        }
        self.fill(path, color);
    }

    fn text(&mut self, content: Arc<Layout>, at: Point, size: f32, color: Color) {
        let solid = color[3] as f32 / 255.0;
        let place = Transform::from_translate(at.x, at.y);
        if let Some(path) = content.path.clone().and_then(|p| p.transform(place)) {
            // Strong next to the letters and faint further out, so it reads as an edge and
            // not as a thick outline.
            let (edge, rim) = (shapes::text_edge(size), shapes::contrast(color));
            self.stroke(&path, with_alpha(rim, solid * 0.4), edge * 2.0);
            self.stroke(&path, with_alpha(rim, solid * 0.75), edge);
            self.fill(path, color);
        }
        if !content.images.is_empty() {
            self.layers.push(Layer::Glyphs(content, at, solid));
        }
    }

    fn step(&mut self, at: Point, number: u32, radius: f32, color: Color) {
        let ring = shapes::step_ring(radius);
        let solid = color[3] as f32 / 255.0;
        let Some(circle) = PathBuilder::from_circle(at.x, at.y, radius) else {
            return;
        };
        self.shadow(&circle, color, ring * 2.0, ring * 2.0);
        self.stroke(&circle, with_alpha(WHITE, solid), ring * 2.0);
        self.fill(circle, color);
        let digits = number.to_string();
        // Long numbers shrink to stay inside the circle.
        let size = match digits.len() {
            1 => 1.25,
            2 => 1.1,
            3 => 0.85,
            n => 2.72 / n as f32,
        } * radius;
        let place = Transform::from_translate(at.x, at.y);
        if let Some(path) = text::centered(&digits, size).and_then(|p| p.transform(place)) {
            self.fill(path, with_alpha(shapes::contrast(color), solid));
        }
    }
}

fn with_alpha(color: Color, factor: f32) -> Color {
    [
        color[0],
        color[1],
        color[2],
        (color[3] as f32 * factor).round() as u8,
    ]
}

/// Draws on `pixels`, which is straight RGBA of the size of `view.area`.
///
/// The rasteriser needs premultiplied colour. Opaque pixels are the same in both forms, so a
/// normal capture is drawn in place. For other images only the changed pixels are converted
/// back, because converting twice would slightly change all of them.
pub fn draw<'a>(pixels: &mut [u8], view: View, drawings: impl IntoIterator<Item = &'a Drawing>) {
    let mut layers = drawings.into_iter().flat_map(|d| &d.layers).peekable();
    if layers.peek().is_none() {
        return;
    }
    let before = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] != 255)
        .then(|| pixels.to_vec());
    if before.is_some() {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(multiply);
    }
    if let Some(mut to) = PixmapMut::from_bytes(pixels, view.area.width, view.area.height) {
        layers.for_each(|layer| layer.draw(&mut to, view));
    }
    let Some(before) = before else { return };
    for (px, old) in pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(before.as_chunks::<4>().0.iter())
    {
        let mut same = *old;
        multiply(&mut same);
        if *px == same {
            px.copy_from_slice(old);
        } else if px[3] != 0 {
            let a = px[3] as u32;
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

fn multiply(px: &mut [u8; 4]) {
    let a = px[3] as u32;
    for c in &mut px[..3] {
        *c = ((*c as u32 * a + 127) / 255) as u8;
    }
}

impl Layer {
    fn draw(&self, to: &mut PixmapMut, view: View) {
        match self {
            Layer::Fill(path, color) => {
                let (b, part) = (path.bounds(), view.part());
                if b.right() < part.left
                    || b.left() > part.right
                    || b.bottom() < part.top
                    || b.top() > part.bottom
                {
                    return;
                }
                let mut paint = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
                to.fill_path(path, &paint, FillRule::Winding, view.transform(), None);
            }
            Layer::Glyphs(content, at, opacity) => {
                let paint = PixmapPaint {
                    opacity: *opacity,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                };
                for (image, left, top) in &content.images {
                    let place = view.transform().pre_translate(at.x + left, at.y + top);
                    to.draw_pixmap(0, 0, image.as_ref(), &paint, place, None);
                }
            }
            Layer::Marker(area, color) => highlight(to.data_mut(), view, *area, *color),
        }
    }
}

/// A marker pen: white paper takes the colour and black text stays black. On a dark screen
/// a real marker would be invisible, so dark pixels also gain a little of the colour.
fn highlight(data: &mut [u8], view: View, area: Rect, color: Color) {
    let f = Frame::from_rect(area).scaled(view.scale);
    let Some(part) = f.outer().intersect(&view.area) else {
        return;
    };
    let strength = color[3] as f32 / 255.0;
    // A dark marker would hide dark text, so it is lightened first.
    let light = ((0.55 - shapes::luminance(color)) / 0.55).clamp(0.0, 1.0) * 0.75;
    let ink: [f32; 3] = std::array::from_fn(|c| {
        let v = color[c] as f32 / 255.0;
        v + (1.0 - v) * light
    });
    let cover = |at: i32, from: f32, to: f32| {
        ((at as f32 + 1.0).min(to) - (at as f32).max(from)).clamp(0.0, 1.0)
    };
    let stride = view.area.width as usize * 4;
    for y in part.y..part.bottom() {
        let row = &mut data[(y - view.area.y) as usize * stride..][..stride];
        let down = cover(y, f.top, f.bottom);
        let start = (part.x - view.area.x) as usize * 4;
        let cells = &mut row[start..start + part.width as usize * 4];
        for (px, x) in cells.as_chunks_mut::<4>().0.iter_mut().zip(part.x..) {
            mark(px, ink, strength * down * cover(x, f.left, f.right));
        }
    }
}

fn mark(px: &mut [u8], ink: [f32; 3], k: f32) {
    const GLOW: f32 = 0.22;
    const ON_NOTHING: f32 = 0.6;
    let alpha = px[3] as f32 / 255.0;
    let get = |c: usize| {
        if alpha > 0.0 {
            px[c] as f32 / 255.0 / alpha
        } else {
            0.0
        }
    };
    let old = [get(0), get(1), get(2)];
    let dark = 1.0 - (0.299 * old[0] + 0.587 * old[1] + 0.114 * old[2]).min(1.0);
    let bare = (1.0 - alpha) * ON_NOTHING * k;
    for c in 0..3 {
        let new = ink[c] * (old[c] + dark * GLOW).min(1.0);
        let v = alpha * (old[c] + (new - old[c]) * k) + bare * ink[c];
        px[c] = (v * 255.0 + 0.5) as u8;
    }
    px[3] = ((alpha + bare) * 255.0 + 0.5) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::document::Style;

    /// The preview skips tiles that no shape touches, so `touches` must never miss a pixel.
    #[test]
    fn touches_covers_every_changed_pixel() {
        const SIDE: u32 = 640;
        let p = |x, y| Point { x, y };
        let area = Rect::new(40, 60, 540, 500);
        let pen = vec![p(30.0, 30.0), p(600.0, 40.0), p(50.0, 600.0), p(90.0, 90.0)];
        let shapes = [
            Shape::Arrow {
                from: p(10.0, 20.0),
                to: p(600.0, 560.0),
            },
            Shape::Line {
                from: p(20.0, 600.0),
                to: p(610.0, 330.0),
            },
            Shape::Box {
                area,
                filled: false,
            },
            Shape::Ellipse {
                area,
                filled: false,
            },
            Shape::Pen { points: pen },
            Shape::Text {
                at: p(100.0, 200.0),
                text: "jungle".into(),
                size: 80.0,
            },
            Shape::Step {
                at: p(300.0, 300.0),
                number: 8,
                radius: 60.0,
            },
        ];
        let mut skipped_in_all = 0;
        for (shape, width) in shapes.iter().flat_map(|s| [1.0, 6.0, 40.0].map(|w| (s, w))) {
            for scale in [1.0, 0.3] {
                let style = Style {
                    width,
                    ..Style::default()
                };
                let a = Annotation {
                    id: 1,
                    shape: shape.clone(),
                    style,
                };
                let side = (SIDE as f32 * scale) as u32;
                let blank = [200, 200, 200, 255].repeat(side as usize * side as usize);
                let mut out = blank.clone();
                let area = Rect::new(0, 0, side, side);
                draw(&mut out, View { area, scale }, [&Drawing::new(&a, scale)]);
                let step = side / 20;
                let mut skipped = 0;
                for i in 0..400i32 {
                    let (x, y) = (i % 20 * step as i32, i / 20 * step as i32);
                    let tile = Rect::new(x, y, step, step);
                    if shapes::touches(&a, View { area: tile, scale }.part()) {
                        continue;
                    }
                    skipped += 1;
                    for y in tile.y as usize..tile.bottom() as usize {
                        let start = (y * side as usize + x as usize) * 4;
                        let row = start..start + step as usize * 4;
                        assert!(out[row.clone()] == blank[row], "{shape:?} {width} {tile:?}");
                    }
                }
                skipped_in_all += skipped;
            }
        }
        // Without this, a version that skips nothing would pass as well.
        assert!(
            skipped_in_all > 5_000,
            "only {skipped_in_all} of 16800 tiles skipped"
        );
    }
}
