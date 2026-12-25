//! Where the selected shape can be grabbed.
use super::Session;
use crate::tools::{Kind, Tool};
use spyglass_core::{document::Annotation, Point};
use spyglass_render::edit::{self, Handle};

impl Session {
    /// The handles that a drag can use. `reach` is as in `press`. A small shape has only
    /// corners, because side handles would cover them.
    pub fn handles(&self, reach: f32) -> Vec<(Handle, Point)> {
        let Some(a) = self.selected() else {
            return Vec::new();
        };
        if self.loose || self.typing.is_some() {
            return Vec::new();
        }
        use Handle::{Bottom, BottomLeft, Left, Right, Top, TopLeft, TopRight};
        let mut handles = edit::handles(a);
        if is_small(a, reach) {
            handles.retain(|(h, _)| !matches!(h, Top | Right | Bottom | Left));
        }
        let pad = pad(a, reach);
        for (h, p) in &mut handles {
            p.x += match h {
                TopLeft | Left | BottomLeft => -pad,
                Top | Bottom => 0.0,
                _ => pad,
            };
            p.y += match h {
                TopLeft | Top | TopRight => -pad,
                Left | Right => 0.0,
                _ => pad,
            };
        }
        handles
    }

    /// The selection frame. It leaves the line of the shape visible.
    pub fn outline(&self, reach: f32) -> Option<(Point, Point)> {
        let a = self.selected()?;
        let (b, pad) = (edit::bounds(a)?, pad(a, reach));
        let corner = |x: i32, y: i32, by: f32| Point {
            x: x as f32 + by,
            y: y as f32 + by,
        };
        let two_ends = matches!(Kind::of(&a.shape), Kind::Arrow | Kind::Line);
        (!two_ends).then(|| (corner(b.x, b.y, -pad), corner(b.right(), b.bottom(), pad)))
    }

    pub fn is_small(&self, reach: f32) -> bool {
        self.selected().is_some_and(|a| is_small(a, reach))
    }

    pub(super) fn handle_at(&self, at: Point, reach: f32) -> Option<Handle> {
        let own = edit::handles(self.selected()?);
        let small = self.is_small(reach);
        // Leaves room to grab a small shape itself, and to draw the next one close to this one.
        let tight = small || self.tool != Tool::Select;
        let near = reach * if tight { 0.8 } else { 1.4 };
        let away = |p: &Point| (p.x - at.x).hypot(p.y - at.y);
        let distance = |(h, shown): &(Handle, Point)| {
            // The real corner works as well as the circle beside it.
            let real = own.iter().find(|(o, _)| o == h && !small);
            real.map_or(f32::MAX, |(_, p)| away(p)).min(away(shown))
        };
        let near_ones = self.handles(reach).into_iter().map(|h| (h.0, distance(&h)));
        near_ones
            .filter(|(_, d)| *d <= near)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(h, _)| h)
    }
}

/// The distance between the shape and its selection frame. Covers and highlights have none, so
/// the next one can start close by.
fn pad(a: &Annotation, reach: f32) -> f32 {
    let kind = Kind::of(&a.shape);
    match kind {
        Kind::Arrow | Kind::Line | Kind::Highlight | Kind::Hide => 0.0,
        _ if kind.has_width() => reach * 0.6 + a.style.width / 2.0,
        _ => reach * 0.6,
    }
}

fn is_small(a: &Annotation, reach: f32) -> bool {
    edit::bounds(a).is_some_and(|b| (b.width.min(b.height) as f32) < reach * 6.0)
}
