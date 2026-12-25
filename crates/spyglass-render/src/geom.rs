//! Floating-point rectangles and guards against unusable coordinates.
use spyglass_core::{Point, Rect};

/// Farther than any real image, and still safe for the rasteriser.
const LIMIT: f32 = 1_000_000.0;

/// `None` for NaN and infinity. Such a shape is not drawn.
pub fn clean(p: Point) -> Option<Point> {
    (p.x.is_finite() && p.y.is_finite()).then(|| Point {
        x: p.x.clamp(-LIMIT, LIMIT),
        y: p.y.clamp(-LIMIT, LIMIT),
    })
}

/// A usable size within `min..=max`. NaN becomes `min`.
pub fn size(value: f32, min: f32, max: f32) -> f32 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

pub fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Frame {
    pub fn at(p: Point) -> Self {
        Self {
            left: p.x,
            top: p.y,
            right: p.x,
            bottom: p.y,
        }
    }
    pub fn from_rect(r: Rect) -> Self {
        let c = |v: i32| (v as f32).clamp(-LIMIT, LIMIT);
        Self {
            left: c(r.x),
            top: c(r.y),
            right: c(r.right()),
            bottom: c(r.bottom()),
        }
    }
    pub fn around(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        points.into_iter().map(Self::at).reduce(|a, b| a.union(b))
    }
    pub fn union(self, o: Self) -> Self {
        Self {
            left: self.left.min(o.left),
            top: self.top.min(o.top),
            right: self.right.max(o.right),
            bottom: self.bottom.max(o.bottom),
        }
    }
    pub fn grow(self, by: f32) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
    pub fn center(&self) -> Point {
        Point {
            x: (self.left + self.right) / 2.0,
            y: (self.top + self.bottom) / 2.0,
        }
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x <= self.right && p.y >= self.top && p.y <= self.bottom
    }
    pub fn scaled(self, s: f32) -> Self {
        Self {
            left: self.left * s,
            top: self.top * s,
            right: self.right * s,
            bottom: self.bottom * s,
        }
    }
    /// The smallest pixel rectangle that covers this frame.
    pub fn outer(&self) -> Rect {
        let (x, y) = (self.left.floor() as i32, self.top.floor() as i32);
        let (r, b) = (self.right.ceil() as i32, self.bottom.ceil() as i32);
        Rect::new(x, y, r.abs_diff(x), b.abs_diff(y))
    }
}

pub fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (r, m) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x, y, r.abs_diff(x), m.abs_diff(y))
}
