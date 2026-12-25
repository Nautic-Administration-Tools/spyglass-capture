//! Icons of the editor on the 16 x 16 grid that both programs use. Each has its own shape and,
//! within a row, its own colour.
use crate::{tools::Tool, widgets::tint};
use egui::{epaint::PathShape, vec2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind};
use spyglass_ui_model::{
    icons::{self as shared, Shape},
    palette::{Palette, Rgb},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Tool(Tool),
    MoreShapes,
    Undo,
    Redo,
    Duplicate,
    Delete,
    Front,
    Back,
    Outline,
    Filled,
    Menu,
    /// From the icons of the whole program.
    Shared(shared::Icon),
}

pub fn colour(icon: Icon, p: &Palette) -> Rgb {
    let pick = |light: Rgb, dark: Rgb| if p.dark { dark } else { light };
    let red = pick([190, 38, 50], [255, 143, 143]);
    let blue = pick([32, 96, 190], [124, 182, 255]);
    let purple = pick([118, 62, 176], [200, 162, 255]);
    let orange = pick([176, 82, 0], [255, 178, 102]);
    let pink = pick([184, 36, 104], [255, 145, 190]);
    let olive = pick([115, 98, 0], [240, 214, 90]);
    let sky = pick([0, 106, 150], [110, 206, 255]);
    match icon {
        Icon::Tool(tool) => match tool {
            Tool::Select | Tool::Hide => p.text,
            Tool::Arrow => red,
            Tool::Box => blue,
            Tool::Text => purple,
            Tool::Step => p.accent,
            Tool::Highlight => olive,
            Tool::Pen => orange,
            Tool::Crop => p.good,
            Tool::Line => sky,
            Tool::Ellipse => pink,
        },
        Icon::MoreShapes => pink,
        Icon::Undo | Icon::Redo => p.muted,
        Icon::Duplicate => blue,
        Icon::Delete => p.bad,
        Icon::Front => p.accent,
        Icon::Back => orange,
        Icon::Outline | Icon::Filled => p.text,
        Icon::Menu => p.muted,
        Icon::Shared(icon) => shared::colour(icon, p),
    }
}

fn line(points: &[(f32, f32)], width: f32) -> Shape {
    Shape::Line {
        points: points.to_vec(),
        width,
        closed: false,
    }
}
fn fill(points: &[(f32, f32)]) -> Shape {
    Shape::Fill {
        points: points.to_vec(),
    }
}
fn block(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Shape {
    Shape::Block {
        area: [x, y, w, h],
        radius,
    }
}
fn frame(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Shape {
    Shape::Frame {
        area: [x, y, w, h],
        radius,
        width: 1.6,
    }
}

/// A part of an ellipse, in degrees.
fn arc(at: (f32, f32), radius: (f32, f32), from: f32, to: f32) -> Vec<(f32, f32)> {
    let point = |i| {
        let a = (from + (to - from) * i as f32 / 24.0).to_radians();
        (at.0 + radius.0 * a.cos(), at.1 + radius.1 * a.sin())
    };
    (0..=24).map(point).collect()
}

pub fn shapes(icon: Icon) -> Vec<Shape> {
    match icon {
        Icon::Tool(Tool::Select) => vec![
            fill(&[(3.5, 1.2), (8.0, 9.6), (3.5, 13.0)]),
            fill(&[(3.5, 1.2), (13.0, 9.6), (8.0, 9.7)]),
            line(&[(7.4, 9.0), (9.7, 14.0)], 2.2),
        ],
        Icon::Tool(Tool::Arrow) => vec![
            line(&[(2.5, 13.5), (10.0, 6.0)], 2.2),
            fill(&[(14.2, 1.8), (12.4, 9.2), (6.8, 3.6)]),
        ],
        Icon::Tool(Tool::Box) => vec![frame(1.8, 3.2, 12.4, 9.6, 1.0)],
        Icon::Tool(Tool::Text) => vec![
            block(2.5, 2.0, 11.0, 2.4, 0.4),
            block(6.8, 2.0, 2.4, 12.2, 0.4),
        ],
        Icon::Tool(Tool::Step) => vec![
            Shape::Ring {
                at: (8.0, 8.0),
                radius: 6.4,
                width: 1.6,
            },
            line(&[(6.4, 6.2), (8.4, 4.7), (8.4, 11.2)], 1.7),
        ],
        Icon::Tool(Tool::Highlight) => vec![
            fill(&[(10.6, 1.4), (14.4, 5.2), (9.0, 10.6), (5.2, 6.8)]),
            fill(&[(4.6, 7.6), (8.2, 11.2), (6.4, 12.0), (3.6, 12.0)]),
            block(1.5, 13.0, 13.0, 1.9, 0.3),
        ],
        Icon::Tool(Tool::Hide) => vec![
            block(1.5, 5.0, 13.0, 6.0, 0.8),
            line(&[(2.2, 2.4), (13.8, 2.4)], 1.3),
            line(&[(2.2, 13.6), (9.5, 13.6)], 1.3),
        ],
        Icon::Tool(Tool::Pen) => vec![
            line(
                &[
                    (1.6, 11.6),
                    (2.6, 8.6),
                    (4.3, 7.4),
                    (5.6, 8.6),
                    (5.2, 11.0),
                    (6.0, 13.2),
                    (7.8, 13.4),
                    (9.2, 12.0),
                ],
                1.6,
            ),
            fill(&[(12.4, 1.4), (15.0, 4.0), (10.8, 8.2), (8.2, 5.6)]),
            fill(&[(7.6, 6.3), (10.1, 8.8), (6.6, 9.8)]),
        ],
        Icon::Tool(Tool::Crop) => vec![
            line(&[(4.2, 1.2), (4.2, 11.8), (14.8, 11.8)], 1.9),
            line(&[(1.2, 4.2), (11.8, 4.2), (11.8, 14.8)], 1.9),
        ],
        Icon::Tool(Tool::Line) => vec![line(&[(2.5, 13.0), (13.5, 3.0)], 2.2)],
        Icon::Tool(Tool::Ellipse) => vec![Shape::Line {
            points: arc((8.0, 8.0), (6.6, 4.8), 0.0, 345.0),
            width: 1.7,
            closed: true,
        }],
        Icon::MoreShapes => vec![
            Shape::Ring {
                at: (5.2, 5.4),
                radius: 3.6,
                width: 1.6,
            },
            frame(8.0, 8.2, 6.4, 5.8, 0.6),
            line(&[(10.2, 4.6), (14.4, 1.8)], 1.6),
        ],
        Icon::Undo => vec![
            line(&arc((8.4, 9.4), (4.9, 4.4), -110.0, 120.0), 1.8),
            fill(&[(1.6, 5.2), (7.2, 1.4), (7.2, 9.0)]),
        ],
        Icon::Redo => vec![
            line(&arc((7.6, 9.4), (4.9, 4.4), 60.0, 290.0), 1.8),
            fill(&[(14.4, 5.2), (8.8, 1.4), (8.8, 9.0)]),
        ],
        Icon::Duplicate => vec![
            frame(1.8, 1.8, 9.0, 9.0, 1.0),
            block(5.6, 5.6, 8.8, 8.8, 1.0),
        ],
        Icon::Delete => vec![
            block(2.4, 3.0, 11.2, 1.7, 0.4),
            block(6.0, 1.3, 4.0, 1.8, 0.4),
            fill(&[(3.6, 5.6), (12.4, 5.6), (11.6, 14.6), (4.4, 14.6)]),
        ],
        Icon::Front => vec![
            block(1.6, 1.6, 9.2, 9.2, 0.8),
            line(&[(13.8, 5.6), (13.8, 13.8), (5.6, 13.8)], 1.6),
        ],
        Icon::Back => vec![
            line(&[(2.2, 10.4), (2.2, 2.2), (10.4, 2.2)], 1.6),
            frame(5.4, 5.4, 8.8, 8.8, 0.8),
        ],
        Icon::Outline => vec![frame(2.2, 3.2, 11.6, 9.6, 1.0)],
        Icon::Filled => vec![block(1.5, 2.5, 13.0, 11.0, 1.4)],
        Icon::Menu => vec![line(&[(4.0, 6.0), (8.0, 10.2), (12.0, 6.0)], 1.8)],
        Icon::Shared(icon) => shared::shapes(icon),
    }
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, p: &Palette) {
    paint_in(painter, rect, icon, tint(colour(icon, p)));
}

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
                painter.circle_stroke(at(p), radius * unit, pen(width));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_ui_model::palette::{contrast, DARK, LIGHT};

    #[test]
    fn tools_differ_by_shape_and_colour() {
        let mut row: Vec<Icon> = Tool::MAIN.into_iter().map(Icon::Tool).collect();
        row.push(Icon::MoreShapes);
        for p in [&LIGHT, &DARK] {
            for icon in Tool::all().map(Icon::Tool).chain([Icon::MoreShapes]) {
                for back in [p.window, p.surface, p.hover] {
                    assert!(contrast(colour(icon, p), back) >= 3.0, "{icon:?}");
                }
            }
            for (i, a) in row.iter().enumerate() {
                for b in &row[i + 1..] {
                    assert_ne!(shapes(*a), shapes(*b));
                    let neutral = [Icon::Tool(Tool::Select), Icon::Tool(Tool::Hide)];
                    if !(neutral.contains(a) && neutral.contains(b)) {
                        assert_ne!(colour(*a, p), colour(*b, p), "{a:?} {b:?}");
                    }
                }
            }
        }
    }
}
