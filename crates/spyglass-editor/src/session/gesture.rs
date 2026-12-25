//! What a drag with the pointer does.
use super::{as_box, Session};
use crate::tools::{Kind, Tool};
use spyglass_core::{
    document::{Annotation, Shape},
    Point, Rect,
};
use spyglass_render::edit::{self, Handle};

#[derive(Clone, Debug)]
pub(super) enum Gesture {
    /// Pressed, but not moved far enough to know what the user wants.
    Pending {
        at: Point,
        hit: Option<u64>,
        slop: f32,
    },
    Draw {
        id: u64,
        kind: Kind,
        from: Point,
    },
    Move {
        before: Annotation,
        from: Point,
    },
    Resize {
        before: Annotation,
        handle: Handle,
        /// From the handle to where it was grabbed, so nothing jumps.
        grip: Point,
    },
    Crop {
        before: Rect,
        from: Point,
        part: CropPart,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) enum CropPart {
    Edge(Handle),
    All,
    New,
}

/// What the pointer would do at a position, for its shape on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Draw,
    Write,
    Move,
    Resize(Handle),
    /// A click selects the shape here.
    Pick,
    Nothing,
}

impl Session {
    /// The selected shape, when a drag may move it.
    fn firm(&self) -> Option<&Annotation> {
        self.selected().filter(|_| !self.loose)
    }

    pub fn aim(&self, at: Point, reach: f32) -> Aim {
        if self.tool == Tool::Crop {
            return match self.crop_part(at, reach) {
                CropPart::Edge(h) => Aim::Resize(h),
                CropPart::All => Aim::Move,
                CropPart::New => Aim::Draw,
            };
        }
        if let Some(a) = self.firm() {
            if let Some(h) = self.handle_at(at, reach) {
                return Aim::Resize(h);
            }
            if edit::hit(a, at, reach) {
                return Aim::Move;
            }
        }
        let hit = edit::hit_test(&self.document, at, reach).and_then(|id| self.annotation(id));
        match (self.tool, hit.map(|a| Kind::of(&a.shape))) {
            (Tool::Select, Some(_)) => Aim::Move,
            (Tool::Select, None) => Aim::Nothing,
            (Tool::Text, _) => Aim::Write,
            (Tool::Step, Some(Kind::Step)) => Aim::Move,
            (Tool::Step, _) | (_, None) => Aim::Draw,
            _ => Aim::Pick,
        }
    }

    /// `reach` is how far from a shape the pointer still touches it, in image pixels. Returns
    /// false when there is nothing to drag, so the host can move the view instead.
    pub fn press(&mut self, at: Point, reach: f32) -> bool {
        self.finish_action();
        if self.tool == Tool::Crop {
            self.gesture = Some(Gesture::Crop {
                before: self.frame(),
                from: at,
                part: self.crop_part(at, reach),
            });
            return true;
        }
        if let Some(before) = self.firm().cloned() {
            if let Some(handle) = self.handle_at(at, reach) {
                let grip = grip(&before, handle, at);
                self.gesture = Some(Gesture::Resize {
                    before,
                    handle,
                    grip,
                });
                return true;
            }
            if edit::hit(&before, at, reach) {
                self.gesture = Some(Gesture::Move { before, from: at });
                return true;
            }
        }
        let hit = edit::hit_test(&self.document, at, reach)
            .and_then(|id| self.annotation(id))
            .cloned();
        let same_kind = |a: &Annotation, kind| Kind::of(&a.shape) == kind;
        match (self.tool, hit) {
            (Tool::Select, None) => {
                self.select(None);
                return false;
            }
            (Tool::Select, Some(before)) => self.take(before, at),
            (Tool::Text, Some(a)) if same_kind(&a, Kind::Text) => {
                self.edit_text(a.id);
            }
            (Tool::Text, _) => {
                let at = self.inside(at);
                self.start_text(at);
            }
            (Tool::Step, Some(before)) if same_kind(&before, Kind::Step) => self.take(before, at),
            (Tool::Step, _) => {
                let at = self.inside(at);
                self.add_step(at);
                if let Some(before) = self.selected().cloned() {
                    self.gesture = Some(Gesture::Move { before, from: at });
                }
            }
            (_, hit) => {
                self.gesture = Some(Gesture::Pending {
                    at,
                    hit: hit.map(|a| a.id),
                    slop: reach * 0.6,
                });
            }
        }
        true
    }

    fn take(&mut self, before: Annotation, from: Point) {
        self.select(Some(before.id));
        self.gesture = Some(Gesture::Move { before, from });
    }

    /// `straight` keeps squares square and lines at steps of 45 degrees.
    pub fn drag(&mut self, at: Point, straight: bool) {
        let Some(gesture) = self.gesture.clone() else {
            return;
        };
        match gesture {
            Gesture::Pending { at: from, slop, .. } => {
                if (at.x - from.x).hypot(at.y - from.y) < slop.max(0.5) {
                    return;
                }
                let Some(kind) = self.tool.kind() else {
                    return;
                };
                let from = self.inside(from);
                let shape = match kind {
                    Kind::Pen => Shape::Pen { points: vec![from] },
                    _ => self.dragged(kind, from, from),
                };
                let id = self.add(shape, self.style(kind));
                self.gesture = Some(Gesture::Draw { id, kind, from });
                self.drag(at, straight);
            }
            Gesture::Draw { id, kind, from } => {
                let mut at = self.inside(at);
                if kind == Kind::Pen {
                    let shape = self.annotation_mut(id).map(|a| &mut a.shape);
                    if let Some(Shape::Pen { points }) = shape {
                        if points.last() != Some(&at) {
                            points.push(at);
                        }
                    }
                    return;
                }
                if straight {
                    at = straighten(kind, from, at);
                }
                let shape = self.dragged(kind, from, at);
                if let Some(a) = self.annotation_mut(id) {
                    a.shape = shape;
                }
            }
            Gesture::Move { before, from } => {
                let moved = edit::moved(&before, at.x - from.x, at.y - from.y);
                let moved = self.reachable(moved);
                if let Some(a) = self.annotation_mut(before.id) {
                    *a = moved;
                }
            }
            Gesture::Resize {
                before,
                handle,
                grip,
            } => {
                let to = less(at, grip);
                let resized = with_size(edit::resized(&before, handle, to));
                if let Some(a) = self.annotation_mut(before.id) {
                    *a = resized;
                }
            }
            Gesture::Crop { before, from, part } => {
                let area = match part {
                    CropPart::Edge(handle) => {
                        let before = as_box(before);
                        let to = less(at, grip(&before, handle, from));
                        area_of(&edit::resized(&before, handle, self.inside(to)))
                    }
                    CropPart::New => {
                        let (a, b) = (self.inside(from), self.inside(at));
                        Some(edit::rect_from_drag(a, b))
                    }
                    CropPart::All => {
                        // Stops at the edge and keeps its size.
                        let whole = self.whole();
                        let along = |by: f32, start: i32, size: u32, all: u32| {
                            let room = all.saturating_sub(size) as i32;
                            start.saturating_add(by.round() as i32).clamp(0, room)
                        };
                        Some(Rect {
                            x: along(at.x - from.x, before.x, before.width, whole.width),
                            y: along(at.y - from.y, before.y, before.height, whole.height),
                            ..before
                        })
                    }
                };
                if let Some(area) = area {
                    self.set_crop(area);
                }
            }
        }
    }

    /// Ends the drag and keeps its result.
    pub fn release(&mut self) {
        match self.gesture.take() {
            None => return,
            Some(Gesture::Pending { hit, .. }) => return self.select(hit),
            Some(Gesture::Draw { id, kind, .. }) => {
                self.loose = kind == Kind::Pen;
                let tiny = self.annotation(id).is_none_or(|a| {
                    edit::bounds(a).is_none_or(|b| b.width.max(b.height) < 3) && kind != Kind::Pen
                });
                if tiny {
                    self.document.annotations.retain(|a| a.id != id);
                    self.select(None);
                }
            }
            Some(Gesture::Resize { before, .. }) => {
                let size = self.selected().filter(|a| **a != before).map(|a| &a.shape);
                match size {
                    Some(Shape::Text { size, .. }) => self.options.text = *size,
                    Some(Shape::Step { radius, .. }) => self.options.step = *radius,
                    _ => {}
                }
            }
            Some(_) => {}
        }
        self.commit(None);
    }

    fn crop_part(&self, at: Point, reach: f32) -> CropPart {
        let frame = self.frame();
        if let Some(handle) = edit::handle_at(&as_box(frame), at, reach * 1.8) {
            return CropPart::Edge(handle);
        }
        // The whole edge can be dragged, not only its handle.
        let near = |a: f32, b: i32| (a - b as f32).abs() <= reach;
        let within = |a: f32, low: i32, high: i32| a >= low as f32 && a <= high as f32;
        let edge = if within(at.y, frame.y, frame.bottom()) && near(at.x, frame.x) {
            Some(Handle::Left)
        } else if within(at.y, frame.y, frame.bottom()) && near(at.x, frame.right()) {
            Some(Handle::Right)
        } else if within(at.x, frame.x, frame.right()) && near(at.y, frame.y) {
            Some(Handle::Top)
        } else if within(at.x, frame.x, frame.right()) && near(at.y, frame.bottom()) {
            Some(Handle::Bottom)
        } else {
            None
        };
        match edge {
            Some(handle) => CropPart::Edge(handle),
            None if self.document.crop.is_some()
                && frame.contains(at.x.floor() as i32, at.y.floor() as i32) =>
            {
                CropPart::All
            }
            None => CropPart::New,
        }
    }

    /// The nearest position on the picture that the user sees.
    fn inside(&self, at: Point) -> Point {
        let area = match self.tool {
            Tool::Crop => self.whole(),
            _ => self.frame(),
        };
        let clamp = |v: f32, low: i32, high: i32| {
            let v = if v.is_nan() { 0.0 } else { v };
            v.clamp(low as f32, high as f32)
        };
        Point {
            x: clamp(at.x, area.x, area.right()),
            y: clamp(at.y, area.y, area.bottom()),
        }
    }

    /// Selects what is at a position and starts no drag, for a right click.
    pub fn pick(&mut self, at: Point, reach: f32) {
        self.finish_action();
        if self.tool != Tool::Crop {
            self.select(edit::hit_test(&self.document, at, reach));
        }
    }

    /// Opens the text at a position, for a double click.
    pub fn edit_text_at(&mut self, at: Point, reach: f32) -> bool {
        self.tool != Tool::Crop
            && edit::hit_test(&self.document, at, reach).is_some_and(|id| self.edit_text(id))
    }

    pub(super) fn dragged(&self, kind: Kind, from: Point, to: Point) -> Shape {
        let area = edit::rect_from_drag(from, to);
        let filled = self.options.filled;
        match kind {
            Kind::Line => Shape::Line { from, to },
            Kind::Box => Shape::Box { area, filled },
            Kind::Ellipse => Shape::Ellipse { area, filled },
            Kind::Highlight => Shape::Highlight { area },
            Kind::Hide => Shape::Redact {
                area,
                cover: self.options.cover,
            },
            _ => Shape::Arrow { from, to },
        }
    }
}

fn grip(a: &Annotation, handle: Handle, at: Point) -> Point {
    let own = edit::handles(a).into_iter().find(|(h, _)| *h == handle);
    own.map_or(Point::default(), |(_, p)| less(at, p))
}

fn less(a: Point, b: Point) -> Point {
    Point {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}

fn area_of(a: &Annotation) -> Option<Rect> {
    match a.shape {
        Shape::Box { area, .. } => Some(area),
        _ => None,
    }
}

/// A shape that was squeezed to nothing could not be grabbed again.
fn with_size(mut a: Annotation) -> Annotation {
    if let Shape::Box { area, .. }
    | Shape::Ellipse { area, .. }
    | Shape::Highlight { area }
    | Shape::Redact { area, .. } = &mut a.shape
    {
        area.width = area.width.max(1);
        area.height = area.height.max(1);
    }
    a
}

fn straighten(kind: Kind, from: Point, to: Point) -> Point {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if matches!(kind, Kind::Arrow | Kind::Line) {
        let step = std::f32::consts::FRAC_PI_4;
        let angle = (dy.atan2(dx) / step).round() * step;
        let length = dx * angle.cos() + dy * angle.sin();
        return Point {
            x: from.x + length * angle.cos(),
            y: from.y + length * angle.sin(),
        };
    }
    let side = dx.abs().max(dy.abs());
    Point {
        x: from.x + side.copysign(dx),
        y: from.y + side.copysign(dy),
    }
}
