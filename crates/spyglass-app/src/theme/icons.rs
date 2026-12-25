//! Paints the shared icons with egui.
use super::color;
use eframe::egui::{
    self, epaint::PathShape, vec2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind,
};
use spyglass_ui_model::{
    icons::{colour, shapes, Icon, Shape},
    palette::Palette,
};

/// In the icon's own colour.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, palette: &Palette) {
    paint_in(painter, rect, icon, color(colour(icon, palette)));
}

/// In one given colour, for example on an accent button.
pub fn paint_in(painter: &Painter, rect: Rect, icon: Icon, ink: Color32) {
    let unit = rect.width().min(rect.height()) / 16.0;
    let origin = rect.center() - vec2(8.0, 8.0) * unit;
    let at = |(x, y): (f32, f32)| -> Pos2 { origin + vec2(x, y) * unit };
    let all = |points: Vec<(f32, f32)>| points.into_iter().map(at).collect::<Vec<_>>();
    let area = |[x, y, w, h]: [f32; 4]| Rect::from_min_size(at((x, y)), vec2(w, h) * unit);
    let pen = |width: f32| Stroke::new(width * unit, ink);
    for shape in shapes(icon) {
        match shape {
            Shape::Line {
                points,
                width,
                closed: false,
            } => {
                // egui has no round line ends, so dots make them.
                for end in [points.first(), points.last()].into_iter().flatten() {
                    painter.circle_filled(at(*end), width * unit / 2.0, ink);
                }
                painter.add(PathShape::line(all(points), pen(width)));
            }
            Shape::Line { points, width, .. } => {
                painter.add(PathShape::closed_line(all(points), pen(width)));
            }
            Shape::Fill { points } => {
                painter.add(egui::Shape::convex_polygon(all(points), ink, Stroke::NONE));
            }
            Shape::Block { area: a, radius } => {
                painter.rect_filled(area(a), radius * unit, ink);
            }
            Shape::Frame {
                area: a,
                radius,
                width,
            } => {
                painter.rect_stroke(area(a), radius * unit, pen(width), StrokeKind::Middle);
            }
            Shape::Dot { at: p, radius } => {
                painter.circle_filled(at(p), radius * unit, ink);
            }
            Shape::Ring {
                at: p,
                radius,
                width,
            } => {
                // egui draws this line outside the circle. The shapes mean the middle of the line.
                let inside = (radius - width / 2.0) * unit;
                painter.circle_stroke(at(p), inside, pen(width));
            }
        }
    }
}
