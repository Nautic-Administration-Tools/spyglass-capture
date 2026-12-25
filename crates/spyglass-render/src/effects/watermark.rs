use super::Settings;
use crate::paint::{self, Drawing, View};
use crate::text;
use spyglass_core::{job::JobContext, registry::Problem, Bitmap, Point};

pub const POSITIONS: [&str; 5] = [
    "Bottom right",
    "Bottom left",
    "Top right",
    "Top left",
    "Centre",
];

pub fn watermark(input: &Bitmap, set: &Settings, _job: &JobContext) -> Result<Bitmap, Problem> {
    let mut out = input.clone();
    let content = set.text("text").trim();
    if content.is_empty() {
        return Ok(out);
    }
    let (w, h) = (input.width() as f32, input.height() as f32);
    let mut size = set.number("size");
    let natural = text::measure_text(content, size);
    // Long text or a small image: shrink the text instead of cutting it off.
    let fit = (w * 0.9 / natural.width.max(1.0)).min(h * 0.9 / natural.height.max(1.0));
    size *= fit.min(1.0);
    let layout = text::layout(content, size);
    let margin = (size * 0.6).min(w * 0.05).min(h * 0.05);
    let (right, bottom) = (
        w - layout.size.width - margin,
        h - layout.size.height - margin,
    );
    let at = match set.text("position") {
        "Bottom left" => (margin, bottom),
        "Top right" => (right, margin),
        "Top left" => (margin, margin),
        "Centre" => ((right + margin) / 2.0, (bottom + margin) / 2.0),
        _ => (right, bottom),
    };
    let mut color = set.color("color");
    color[3] = (color[3] as f32 * set.number("opacity") / 100.0).round() as u8;
    let view = View::whole(input.width(), input.height());
    let label = Drawing::label(layout, Point { x: at.0, y: at.1 }, size, color);
    paint::draw(out.pixels_mut(), view, [&label]);
    Ok(out)
}
