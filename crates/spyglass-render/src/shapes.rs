//! The outline of each shape in image pixels, shared by drawing, bounds and hit testing.
use crate::geom::{clean, distance, size, Frame};
use crate::text;
use spyglass_core::{
    document::{Annotation, Color, Shape},
    Point,
};
use tiny_skia::{Path, PathBuilder};

pub const NAVY: Color = [16, 28, 46, 255];
pub const WHITE: Color = [255; 4];

pub fn line_width(annotation: &Annotation) -> f32 {
    size(annotation.style.width, 0.5, 400.0)
}

pub fn step_radius(radius: f32) -> f32 {
    size(radius, 4.0, 2000.0)
}

/// How far a soft shadow reaches from a line of this width.
pub fn shadow_reach(width: f32) -> f32 {
    (width * 0.5).clamp(1.5, 6.0)
}

pub fn text_edge(size: f32) -> f32 {
    (size * 0.075).clamp(1.0, 8.0)
}

pub fn step_ring(radius: f32) -> f32 {
    (radius * 0.13).max(1.2)
}

/// Relative luminance, from 0 for black to 1 for white.
pub fn luminance(color: Color) -> f32 {
    let l = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * l(color[0]) + 0.7152 * l(color[1]) + 0.0722 * l(color[2])
}

/// White or navy, whichever reads better on or around `color`.
pub fn contrast(color: Color) -> Color {
    if luminance(color) > 0.36 {
        NAVY
    } else {
        WHITE
    }
}

/// Seven corners: tail, neck, barb, tip and back again.
pub struct Arrow {
    pub corners: [Point; 7],
    /// Width of the line that rounds the corners.
    pub rounding: f32,
}

/// `None` when the arrow has no length yet.
pub fn arrow(from: Point, to: Point, width: f32) -> Option<Arrow> {
    let (from, to) = (clean(from)?, clean(to)?);
    let length = distance(from, to);
    if length < 1.0 {
        return None;
    }
    // The head may use at most 70% of a short arrow. The rest shrinks with it.
    let k = (0.7 * length / (9.0 + 3.6 * width)).min(1.0);
    let (head, barb, neck) = (
        (9.0 + 3.6 * width) * k,
        (4.0 + 1.6 * width) * k,
        0.55 * width * k,
    );
    let tail = neck * 0.3;
    let rounding = 0.4 * width * k;
    let (ux, uy) = ((to.x - from.x) / length, (to.y - from.y) / length);
    let at = |along: f32, side: f32| Point {
        x: from.x + ux * along - uy * side,
        y: from.y + uy * along + ux * side,
    };
    // The round corner adds to the point, so the tip starts a little earlier.
    let tip = length - rounding * 0.5;
    let notch = tip - head * 0.8;
    let corners = [
        at(0.0, tail),
        at(notch, neck),
        at(tip - head, barb),
        at(tip, 0.0),
        at(tip - head, -barb),
        at(notch, -neck),
        at(0.0, -tail),
    ];
    Some(Arrow { corners, rounding })
}

pub fn polygon(points: &[Point]) -> Option<Path> {
    let mut path = PathBuilder::new();
    let (first, rest) = points.split_first()?;
    path.move_to(first.x, first.y);
    for p in rest {
        path.line_to(p.x, p.y);
    }
    path.close();
    path.finish()
}

pub fn line(from: Point, to: Point) -> Option<Path> {
    let (from, to) = (clean(from)?, clean(to)?);
    let mut path = PathBuilder::new();
    path.move_to(from.x, from.y);
    // A line without length still shows a dot under the pointer.
    path.line_to(if from == to { to.x + 0.01 } else { to.x }, to.y);
    path.finish()
}

/// Curves through the middle of each pair of points, which hides the jitter of a mouse.
pub fn pen(points: &[Point]) -> Option<Path> {
    let points: Vec<Point> = points.iter().filter_map(|p| clean(*p)).collect();
    match points.as_slice() {
        [] => None,
        [p] => line(*p, *p),
        [a, b] => line(*a, *b),
        [first, middle @ .., last] => {
            let mut path = PathBuilder::with_capacity(points.len() + 1, points.len() * 2);
            path.move_to(first.x, first.y);
            for pair in points[1..].windows(2).take(middle.len()) {
                let (c, n) = (pair[0], pair[1]);
                path.quad_to(c.x, c.y, (c.x + n.x) / 2.0, (c.y + n.y) / 2.0);
            }
            path.line_to(last.x, last.y);
            path.finish()
        }
    }
}

pub fn rounded(f: Frame, radius: f32) -> Option<Path> {
    let r = radius.min(f.width() / 2.0).min(f.height() / 2.0).max(0.0);
    // Distance of the control points for a quarter circle.
    let c = r * 0.447_715;
    let mut p = PathBuilder::new();
    p.move_to(f.left + r, f.top);
    p.line_to(f.right - r, f.top);
    p.cubic_to(f.right - c, f.top, f.right, f.top + c, f.right, f.top + r);
    p.line_to(f.right, f.bottom - r);
    p.cubic_to(
        f.right,
        f.bottom - c,
        f.right - c,
        f.bottom,
        f.right - r,
        f.bottom,
    );
    p.line_to(f.left + r, f.bottom);
    p.cubic_to(
        f.left + c,
        f.bottom,
        f.left,
        f.bottom - c,
        f.left,
        f.bottom - r,
    );
    p.line_to(f.left, f.top + r);
    p.cubic_to(f.left, f.top + c, f.left + c, f.top, f.left + r, f.top);
    p.close();
    p.finish()
}

pub fn ellipse(f: Frame) -> Option<Path> {
    let rect = tiny_skia::Rect::from_ltrb(f.left, f.top, f.right, f.bottom)?;
    PathBuilder::from_oval(rect)
}

/// The box that a user would draw around the shape, without line width or shadow.
pub fn frame(annotation: &Annotation) -> Option<Frame> {
    match &annotation.shape {
        Shape::Arrow { from, to } | Shape::Line { from, to } => {
            Some(Frame::at(clean(*from)?).union(Frame::at(clean(*to)?)))
        }
        Shape::Box { area, .. }
        | Shape::Ellipse { area, .. }
        | Shape::Highlight { area }
        | Shape::Redact { area, .. } => Some(Frame::from_rect(*area)),
        Shape::Pen { points } => Frame::around(points.iter().filter_map(|p| clean(*p))),
        Shape::Text { at, text, size } => {
            let (at, s) = (clean(*at)?, text::measure_text(text, *size));
            Some(Frame {
                left: at.x,
                top: at.y,
                right: at.x + s.width,
                bottom: at.y + s.height,
            })
        }
        Shape::Step { at, radius, .. } => Some(Frame::at(clean(*at)?).grow(step_radius(*radius))),
    }
}

/// Everything that drawing may touch, with room for line width, shadow and smooth edges.
pub fn ink(annotation: &Annotation) -> Option<Frame> {
    let frame = frame(annotation)?;
    let width = line_width(annotation);
    // The shadow is wider than its reach because it also moves down.
    let soft = |w: f32| shadow_reach(w) * 2.5 + 1.0;
    Some(match &annotation.shape {
        Shape::Arrow { .. } => frame.grow(4.0 + 1.8 * width + soft(width)),
        Shape::Line { .. } | Shape::Box { .. } | Shape::Ellipse { .. } | Shape::Pen { .. } => {
            frame.grow(width / 2.0 + soft(width))
        }
        Shape::Highlight { .. } | Shape::Redact { .. } => frame,
        Shape::Text { at, text, size: s } => {
            let (at, ink) = (clean(*at)?, text::layout(text, *s).ink());
            let ink = Frame {
                left: ink.left + at.x,
                top: ink.top + at.y,
                right: ink.right + at.x,
                bottom: ink.bottom + at.y,
            };
            ink.union(frame)
                .grow(text_edge(size(*s, 1.0, 2000.0)) + 1.0)
        }
        Shape::Step { radius, .. } => {
            let ring = step_ring(step_radius(*radius));
            frame.grow(ring + soft(ring * 2.0))
        }
    })
}

/// Whether drawing `annotation` can change anything inside `part`, both in image pixels. More
/// exact than [`ink`] for thin and hollow shapes, so a long diagonal arrow costs little.
pub fn touches(annotation: &Annotation, part: Frame) -> bool {
    let (Some(ink), Some(frame)) = (ink(annotation), frame(annotation)) else {
        return false;
    };
    let overlap = |a: Frame, b: Frame| {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    };
    if !overlap(ink, part) {
        return false;
    }
    let pad = frame.left - ink.left;
    let near = part.grow(pad);
    match &annotation.shape {
        Shape::Arrow { from, to } | Shape::Line { from, to } => match (clean(*from), clean(*to)) {
            (Some(from), Some(to)) => crosses(near, from, to),
            _ => false,
        },
        // Each curve stays inside the box around three successive points.
        Shape::Pen { points } if points.len() > 2 => points.windows(3).any(|p| {
            let clean = p.iter().filter_map(|p| clean(*p));
            Frame::around(clean).is_none_or(|b| overlap(b.grow(0.1), near))
        }),
        Shape::Box { filled: false, .. } => {
            // The rounded corner bends inwards by less than its radius.
            let hole = frame.grow(-pad - 2.0 - line_width(annotation));
            !holds(hole, part)
        }
        Shape::Ellipse { filled: false, .. } => {
            // The largest box inside an ellipse.
            let c = frame.center();
            let (w, h) = (frame.width() * 0.3535, frame.height() * 0.3535);
            let hole = Frame {
                left: c.x - w,
                right: c.x + w,
                top: c.y - h,
                bottom: c.y + h,
            };
            !holds(hole.grow(-pad), part)
        }
        _ => true,
    }
}

fn holds(outer: Frame, inner: Frame) -> bool {
    outer.left < inner.left
        && outer.top < inner.top
        && outer.right > inner.right
        && outer.bottom > inner.bottom
}

/// Whether the line from `a` to `b` passes through `f`.
fn crosses(f: Frame, a: Point, b: Point) -> bool {
    let (mut enter, mut leave) = (0.0f32, 1.0f32);
    for (from, delta, low, high) in [
        (a.x, b.x - a.x, f.left, f.right),
        (a.y, b.y - a.y, f.top, f.bottom),
    ] {
        if delta == 0.0 {
            if from < low || from > high {
                return false;
            }
            continue;
        }
        let (t, u) = ((low - from) / delta, (high - from) / delta);
        enter = enter.max(t.min(u));
        leave = leave.min(t.max(u));
    }
    enter <= leave
}
