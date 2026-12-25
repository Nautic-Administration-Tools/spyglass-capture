//! Finds, moves and resizes annotations for the editor.
//!
//! [`moved`] and [`resized`] take the annotation as it was when the drag began, and return a
//! new one. Pass the total movement each time, so rounding never adds up.
use crate::geom::{clean, distance, Frame};
use crate::{shapes, text};
use spyglass_core::{
    document::{Annotation, Document, Shape},
    Point, Rect,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    /// The two ends of an arrow or a line.
    Start,
    End,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

use Handle::*;
const CORNERS: [Handle; 4] = [TopLeft, TopRight, BottomRight, BottomLeft];
const SIDES: [Handle; 4] = [Top, Right, Bottom, Left];

impl Handle {
    /// -1 for the left or top edge, 1 for the right or bottom edge, 0 for neither.
    fn edges(self) -> (i8, i8) {
        match self {
            TopLeft => (-1, -1),
            Top => (0, -1),
            TopRight => (1, -1),
            Right => (1, 0),
            BottomRight => (1, 1),
            Bottom => (0, 1),
            BottomLeft => (-1, 1),
            Left => (-1, 0),
            Start | End => (0, 0),
        }
    }
}

/// The selection box in image pixels, without line width and shadow. It can lie partly or
/// fully outside the image. `None` for a shape without usable coordinates.
pub fn bounds(annotation: &Annotation) -> Option<Rect> {
    shapes::frame(annotation).map(|f| f.outer())
}

/// The box that drawing may touch: [`bounds`] with line width, shadow and arrow head.
pub fn ink_bounds(annotation: &Annotation) -> Option<Rect> {
    shapes::ink(annotation).map(|f| f.outer())
}

/// The rectangle between two pointer positions, in any drag direction.
pub fn rect_from_drag(a: Point, b: Point) -> Rect {
    match (clean(a), clean(b)) {
        (Some(a), Some(b)) => Frame::at(a).union(Frame::at(b)).outer(),
        _ => Rect::default(),
    }
}

/// The topmost annotation at `at`. Redactions come last, because they are drawn below the rest.
/// `tolerance` is in image pixels: divide the tolerance on screen by the zoom.
pub fn hit_test(document: &Document, at: Point, tolerance: f32) -> Option<u64> {
    let redaction = |a: &&Annotation| matches!(a.shape, Shape::Redact { .. });
    let list = || document.annotations.iter().rev();
    list()
        .filter(|a| !redaction(a))
        .chain(list().filter(redaction))
        .find(|a| hit(a, at, tolerance))
        .map(|a| a.id)
}

/// Whether `at` touches the drawn shape. The inside of an unfilled box does not count, so
/// shapes within it stay reachable.
pub fn hit(annotation: &Annotation, at: Point, tolerance: f32) -> bool {
    let Some(at) = clean(at) else { return false };
    let Some(frame) = shapes::frame(annotation) else {
        return false;
    };
    let slack = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    let width = shapes::line_width(annotation);
    let reach = width / 2.0 + slack;
    match &annotation.shape {
        Shape::Line { from, to } => segment(at, *from, *to) <= reach,
        Shape::Arrow { from, to } => {
            segment(at, *from, *to) <= reach
                || shapes::arrow(*from, *to, width).is_some_and(|a| {
                    let head = &a.corners[1..6];
                    inside(head, at) || outline(head, at) <= slack + a.rounding / 2.0
                })
        }
        Shape::Pen { points } => match points.as_slice() {
            [only] => distance(*only, at) <= reach,
            _ => points.windows(2).any(|p| segment(at, p[0], p[1]) <= reach),
        },
        Shape::Box { filled: false, .. } => {
            let hole = frame.grow(-reach);
            let hollow = hole.width() > 0.0 && hole.height() > 0.0 && hole.contains(at);
            frame.grow(reach).contains(at) && !hollow
        }
        Shape::Ellipse { filled, .. } => {
            let c = frame.center();
            let (x, y) = (at.x - c.x, at.y - c.y);
            let (a, b) = (
                (frame.width() / 2.0).max(0.5),
                (frame.height() / 2.0).max(0.5),
            );
            let level = (x / a).powi(2) + (y / b).powi(2) - 1.0;
            // First-order distance to the edge, exact enough for a few pixels.
            let slope = 2.0 * (x / (a * a)).hypot(y / (b * b));
            (*filled && level <= 0.0) || level.abs() <= reach * slope
        }
        Shape::Step { at: center, .. } => distance(*center, at) <= frame.width() / 2.0 + slack,
        Shape::Box { .. } | Shape::Highlight { .. } | Shape::Text { .. } | Shape::Redact { .. } => {
            frame.grow(slack).contains(at)
        }
    }
}

fn segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        ((p.x - a.x) * dx + (p.y - a.y) * dy) / length
    } else {
        0.0
    };
    let t = t.clamp(0.0, 1.0);
    distance(
        p,
        Point {
            x: a.x + dx * t,
            y: a.y + dy * t,
        },
    )
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn outline(points: &[Point], p: Point) -> f32 {
    edges(points)
        .map(|(a, b)| segment(p, a, b))
        .fold(f32::INFINITY, f32::min)
}

fn inside(points: &[Point], p: Point) -> bool {
    let crossed = |&(a, b): &(Point, Point)| {
        (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
    };
    edges(points).filter(crossed).count() % 2 == 1
}

/// The handles to show for a selected annotation, with their positions in image pixels.
pub fn handles(annotation: &Annotation) -> Vec<(Handle, Point)> {
    let Some(frame) = shapes::frame(annotation) else {
        return Vec::new();
    };
    match &annotation.shape {
        Shape::Arrow { from, to } | Shape::Line { from, to } => vec![(Start, *from), (End, *to)],
        // These keep their proportions, so only corners make sense.
        Shape::Text { .. } | Shape::Step { .. } => {
            CORNERS.iter().map(|h| (*h, position(frame, *h))).collect()
        }
        _ => CORNERS
            .iter()
            .chain(&SIDES)
            .map(|h| (*h, position(frame, *h)))
            .collect(),
    }
}

/// The handle under the pointer, the nearest one first.
pub fn handle_at(annotation: &Annotation, at: Point, tolerance: f32) -> Option<Handle> {
    handles(annotation)
        .into_iter()
        .map(|(h, p)| (h, distance(p, at)))
        .filter(|(_, d)| *d <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(h, _)| h)
}

fn position(f: Frame, handle: Handle) -> Point {
    let pick = |edge: i8, low: f32, high: f32| match edge {
        -1 => low,
        1 => high,
        _ => (low + high) / 2.0,
    };
    let (x, y) = handle.edges();
    Point {
        x: pick(x, f.left, f.right),
        y: pick(y, f.top, f.bottom),
    }
}

/// The annotation after a move by `dx`, `dy` from where the drag began.
pub fn moved(annotation: &Annotation, dx: f32, dy: f32) -> Annotation {
    let mut out = annotation.clone();
    let Some(by) = clean(Point { x: dx, y: dy }) else {
        return out;
    };
    let point = |p: &mut Point| {
        p.x += by.x;
        p.y += by.y;
    };
    match &mut out.shape {
        Shape::Arrow { from, to } | Shape::Line { from, to } => {
            point(from);
            point(to);
        }
        Shape::Box { area, .. }
        | Shape::Ellipse { area, .. }
        | Shape::Highlight { area }
        | Shape::Redact { area, .. } => {
            area.x = area.x.saturating_add(by.x.round() as i32);
            area.y = area.y.saturating_add(by.y.round() as i32);
        }
        Shape::Pen { points } => points.iter_mut().for_each(point),
        Shape::Text { at, .. } | Shape::Step { at, .. } => point(at),
    }
    out
}

/// The annotation after its `handle` was dragged to `to`. Dragging past the opposite side
/// flips the shape. Text and badges only change size and never flip.
pub fn resized(annotation: &Annotation, handle: Handle, to: Point) -> Annotation {
    let mut out = annotation.clone();
    let (Some(to), Some(old)) = (clean(to), shapes::frame(annotation)) else {
        return out;
    };
    let (ex, ey) = handle.edges();
    // Not ordered yet: left can be greater than right during a reversed drag.
    let new = Frame {
        left: if ex < 0 { to.x } else { old.left },
        right: if ex > 0 { to.x } else { old.right },
        top: if ey < 0 { to.y } else { old.top },
        bottom: if ey > 0 { to.y } else { old.bottom },
    };
    match &mut out.shape {
        Shape::Arrow { from, to: end } | Shape::Line { from, to: end } => match handle {
            Start => *from = to,
            End => *end = to,
            _ => {}
        },
        _ if matches!(handle, Start | End) => {}
        Shape::Box { area, .. }
        | Shape::Ellipse { area, .. }
        | Shape::Highlight { area }
        | Shape::Redact { area, .. } => {
            let corner = |x, y| Point { x, y };
            *area = rect_from_drag(corner(new.left, new.top), corner(new.right, new.bottom));
        }
        Shape::Pen { points } => {
            let map = |v: f32, a: f32, b: f32, c: f32, d: f32| {
                if b > a {
                    c + (v - a) / (b - a) * (d - c)
                } else {
                    v
                }
            };
            for p in points {
                p.x = map(p.x, old.left, old.right, new.left, new.right);
                p.y = map(p.y, old.top, old.bottom, new.top, new.bottom);
            }
        }
        Shape::Text { at, text, size } => {
            let growth = |new: f32, old: f32| if old > 0.0 { new / old } else { 0.0 };
            // Signed, so a drag past the other corner gives the smallest text.
            let factor = growth(new.width(), old.width()).max(growth(new.height(), old.height()));
            *size = crate::geom::size(*size * factor, 6.0, 800.0);
            let now = text::measure_text(text, *size);
            // The opposite corner stays in place.
            at.x = if ex < 0 {
                old.right - now.width
            } else {
                old.left
            };
            at.y = if ey < 0 {
                old.bottom - now.height
            } else {
                old.top
            };
        }
        Shape::Step { at, radius, .. } => {
            *radius = shapes::step_radius((to.x - at.x).abs().max((to.y - at.y).abs()));
        }
    }
    out
}
