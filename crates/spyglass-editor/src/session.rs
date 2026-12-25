//! What the user is editing: the document, the selection, the chosen tool and its settings.
//! Every finished change is one undo step and asks for an automatic save.
mod gesture;
mod handles;
mod order;
pub use gesture::Aim;

use crate::{
    history::{History, Merge},
    tools::{Kind, Sizes, Tool},
};
use gesture::Gesture;
use spyglass_core::{
    document::{Annotation, Color, Cover, Document, Shape, Style},
    Point, Rect,
};
use spyglass_render::edit::{self, Handle};

/// The settings for the next shape. A change to a selected shape also changes these.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub ink: Color,
    pub marker: Color,
    pub cover_color: Color,
    pub cover: Cover,
    pub width: f32,
    pub filled: bool,
    pub text: f32,
    pub step: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Typing {
    id: u64,
}

pub struct Session {
    document: Document,
    size: (u32, u32),
    sizes: Sizes,
    tool: Tool,
    options: Options,
    selected: Option<u64>,
    /// The selection is a pen stroke that was just drawn. The next stroke may start on it.
    loose: bool,
    history: History,
    gesture: Option<Gesture>,
    typing: Option<Typing>,
    /// The copied shape, and how often it was pasted.
    held: Option<(Annotation, u32)>,
    changed: bool,
}

impl Session {
    pub fn new(document: Document, width: u32, height: u32) -> Self {
        let sizes = Sizes::new(width, height);
        Self {
            history: History::new(&document),
            document,
            size: (width, height),
            sizes,
            tool: Tool::Select,
            options: Options {
                ink: Style::default().color,
                marker: Kind::Highlight.colors()[0].1,
                cover_color: Kind::Hide.colors()[0].1,
                cover: Cover::Solid,
                width: sizes.widths[1],
                filled: false,
                text: sizes.texts[1],
                step: sizes.steps[1],
            },
            selected: None,
            loose: false,
            gesture: None,
            typing: None,
            held: None,
            changed: false,
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn sizes(&self) -> &Sizes {
        &self.sizes
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn whole(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }
    /// The crop, or the whole image.
    pub fn frame(&self) -> Rect {
        self.document.crop.unwrap_or(self.whole())
    }

    /// The document when it must be saved. A text that is still empty is left out.
    pub fn take_change(&mut self) -> Option<Document> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let mut document = self.document.clone();
        document.annotations.retain(|a| !is_blank(a));
        Some(document)
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.finish_action();
        if tool != Tool::Select {
            self.select(None);
        }
        self.tool = tool;
    }

    // Selection.

    pub fn selected(&self) -> Option<&Annotation> {
        self.annotation(self.selected?)
    }

    pub fn annotation(&self, id: u64) -> Option<&Annotation> {
        self.document.annotations.iter().find(|a| a.id == id)
    }

    fn annotation_mut(&mut self, id: u64) -> Option<&mut Annotation> {
        self.document.annotations.iter_mut().find(|a| a.id == id)
    }

    fn index(&self) -> Option<usize> {
        let id = self.selected?;
        self.document.annotations.iter().position(|a| a.id == id)
    }

    pub fn select(&mut self, id: Option<u64>) {
        if self.selected != id {
            self.history.seal();
        }
        self.selected = id;
        self.loose = false;
    }

    /// The next or the previous shape, for the keyboard.
    pub fn select_next(&mut self, forward: bool) {
        self.finish_action();
        let count = self.document.annotations.len();
        if count == 0 {
            return;
        }
        let next = match (self.index(), forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
        };
        self.select(Some(self.document.annotations[next].id));
    }

    // Changes.

    fn commit(&mut self, merge: Option<Merge>) {
        self.changed |= self.history.record(&self.document, merge);
    }

    fn fresh_id(&mut self) -> u64 {
        let used = self.document.annotations.iter().map(|a| a.id + 1).max();
        let id = self.document.next_id.max(used.unwrap_or(1)).max(1);
        self.document.next_id = id + 1;
        id
    }

    /// Adds a shape on top and selects it. The caller commits.
    fn add(&mut self, shape: Shape, style: Style) -> u64 {
        let id = self.fresh_id();
        self.document
            .annotations
            .push(Annotation { id, shape, style });
        self.select(Some(id));
        id
    }

    fn style(&self, kind: Kind) -> Style {
        let color = match kind {
            Kind::Highlight => self.options.marker,
            Kind::Hide => self.options.cover_color,
            _ => self.options.ink,
        };
        Style {
            color,
            width: self.options.width,
        }
    }

    fn next_step(&self) -> u32 {
        let numbers = self.document.annotations.iter().filter_map(step_number);
        numbers.max().unwrap_or(0).saturating_add(1)
    }

    /// The kind whose settings the options bar shows: of the selected shape, or else of the tool.
    pub fn kind(&self) -> Option<Kind> {
        match self.selected() {
            Some(a) => Some(Kind::of(&a.shape)),
            None => self.tool.kind(),
        }
    }

    pub fn color(&self) -> Option<Color> {
        match self.selected() {
            Some(a) => Some(a.style.color),
            None => Some(self.style(self.tool.kind()?).color),
        }
    }

    pub fn set_color(&mut self, color: Color) {
        match self.kind() {
            Some(Kind::Highlight) => self.options.marker = color,
            Some(Kind::Hide) => self.options.cover_color = color,
            Some(_) => self.options.ink = color,
            None => return,
        }
        self.change(|a| a.style.color = color);
    }

    /// Line width, badge radius or text size, whichever the kind has.
    pub fn thickness(&self) -> f32 {
        match self.selected().map(|a| (&a.shape, a.style.width)) {
            Some((Shape::Text { size, .. }, _)) => *size,
            Some((Shape::Step { radius, .. }, _)) => *radius,
            Some((_, width)) => width,
            None => match self.tool.kind() {
                Some(Kind::Text) => self.options.text,
                Some(Kind::Step) => self.options.step,
                _ => self.options.width,
            },
        }
    }

    pub fn set_thickness(&mut self, value: f32) {
        match self.kind() {
            Some(Kind::Text) => self.options.text = value,
            Some(Kind::Step) => self.options.step = value,
            Some(kind) if kind.has_width() => self.options.width = value,
            _ => return,
        }
        self.change(|a| match &mut a.shape {
            Shape::Text { size, .. } => *size = value,
            Shape::Step { radius, .. } => *radius = value,
            _ => a.style.width = value,
        });
    }

    pub fn filled(&self) -> bool {
        match self.selected().map(|a| &a.shape) {
            Some(Shape::Box { filled, .. } | Shape::Ellipse { filled, .. }) => *filled,
            _ => self.options.filled,
        }
    }

    pub fn set_filled(&mut self, on: bool) {
        self.options.filled = on;
        self.change(|a| {
            if let Shape::Box { filled, .. } | Shape::Ellipse { filled, .. } = &mut a.shape {
                *filled = on;
            }
        });
    }

    pub fn cover(&self) -> Cover {
        match self.selected().map(|a| &a.shape) {
            Some(Shape::Redact { cover, .. }) => *cover,
            _ => self.options.cover,
        }
    }

    pub fn set_cover(&mut self, to: Cover) {
        self.options.cover = to;
        self.change(|a| {
            if let Shape::Redact { cover, .. } = &mut a.shape {
                *cover = to;
            }
        });
    }

    fn change(&mut self, apply: impl FnOnce(&mut Annotation)) {
        let Some(id) = self.selected else { return };
        if let Some(a) = self.annotation_mut(id) {
            apply(a);
        }
        if self.typing.is_some() {
            // Part of the text step that ends later.
            self.changed = true;
        } else {
            self.commit(None);
        }
    }

    /// Moves by whole image pixels. Repeated nudges are one undo step.
    pub fn nudge(&mut self, dx: f32, dy: f32) {
        self.adjust("nudge", |a| edit::moved(a, dx, dy));
    }

    /// Makes the shape larger or smaller from its lower right corner or its end.
    pub fn stretch(&mut self, dx: f32, dy: f32) {
        self.adjust("stretch", |a| {
            let handles = edit::handles(a);
            let last = handles
                .iter()
                .find(|(h, _)| matches!(h, Handle::End | Handle::BottomRight));
            match last {
                Some((h, at)) => edit::resized(
                    a,
                    *h,
                    Point {
                        x: at.x + dx,
                        y: at.y + dy,
                    },
                ),
                None => a.clone(),
            }
        });
    }

    fn adjust(&mut self, key: &'static str, change: impl Fn(&Annotation) -> Annotation) {
        if self.is_busy() {
            return;
        }
        if self.tool == Tool::Crop {
            let area = match change(&as_box(self.frame())).shape {
                Shape::Box { area, .. } => area,
                _ => return,
            };
            self.set_crop(area);
            return self.commit(Some((key, 0)));
        }
        let Some(before) = self.selected() else {
            return;
        };
        let (id, after) = (before.id, self.reachable(change(before)));
        if let Some(a) = self.annotation_mut(id) {
            *a = after;
        }
        self.commit(Some((key, id)));
    }

    /// Moves a shape back so that a part of it stays on the picture.
    fn reachable(&self, a: Annotation) -> Annotation {
        let Some(b) = edit::bounds(&a) else { return a };
        let edge = 6.0 * self.sizes.unit;
        let view = self.frame();
        let push = |low: i32, high: i32, start: i32, size: u32| {
            let (low, high) = ((low - start) as f32, (high - start) as f32);
            let edge = edge.min(size as f32 / 2.0);
            (edge - high).max(0.0) - (low - (size as f32 - edge)).max(0.0)
        };
        let (dx, dy) = (
            push(b.x, b.right(), view.x, view.width),
            push(b.y, b.bottom(), view.y, view.height),
        );
        if dx == 0.0 && dy == 0.0 {
            a
        } else {
            edit::moved(&a, dx, dy)
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo() || self.typing.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) {
        self.finish_action();
        self.changed |= self.history.undo(&mut self.document);
        self.after_travel();
    }

    pub fn redo(&mut self) {
        self.finish_action();
        self.changed |= self.history.redo(&mut self.document);
        self.after_travel();
    }

    fn after_travel(&mut self) {
        if self.selected().is_none() {
            self.select(None);
        }
    }

    // Crop.

    /// Clamps to the image. An area as large as the image is no crop.
    fn set_crop(&mut self, area: Rect) {
        let whole = self.whole();
        let area = area
            .intersect(&whole)
            .filter(|a| a.width >= 4 && a.height >= 4);
        if let Some(area) = area {
            self.document.crop = (area != whole).then_some(area);
        }
    }

    pub fn remove_crop(&mut self) {
        self.finish_action();
        self.document.crop = None;
        self.commit(None);
    }

    // Text.

    pub fn typing(&self) -> Option<&Annotation> {
        self.annotation(self.typing?.id)
    }

    /// Opens a text for typing. Other shapes have no text.
    pub fn edit_text(&mut self, id: u64) -> bool {
        self.finish_action();
        let is_text = self
            .annotation(id)
            .is_some_and(|a| matches!(a.shape, Shape::Text { .. }));
        if is_text {
            self.select(Some(id));
            self.typing = Some(Typing { id });
        }
        is_text
    }

    /// `at` becomes the middle of the first line.
    fn start_text(&mut self, at: Point) {
        let size = self.options.text;
        let shape = Shape::Text {
            at: Point {
                x: at.x,
                y: at.y - size * 0.625,
            },
            text: String::new(),
            size,
        };
        let id = self.add(shape, self.style(Kind::Text));
        self.typing = Some(Typing { id });
    }

    pub fn set_text(&mut self, new: &str) {
        let Some(Typing { id }) = self.typing else {
            return;
        };
        if let Some(Shape::Text { text, .. }) = self.annotation_mut(id).map(|a| &mut a.shape) {
            if text != new {
                new.clone_into(text);
                self.changed = true;
            }
        }
    }

    /// Keeps the text as one undo step. A text without letters disappears.
    pub fn finish_text(&mut self) {
        let Some(Typing { id }) = self.typing.take() else {
            return;
        };
        if self.annotation(id).is_none_or(is_blank) {
            self.document.annotations.retain(|a| a.id != id);
            self.select(None);
        }
        self.commit(None);
    }

    /// A shape in the middle of the view, for people who do not use a mouse.
    pub fn place(&mut self, at: Point) {
        self.finish_action();
        let Some(kind) = self.tool.kind() else {
            return;
        };
        let u = self.sizes.unit;
        let (from, to) = (
            Point {
                x: at.x - 80.0 * u,
                y: at.y - 40.0 * u,
            },
            Point {
                x: at.x + 80.0 * u,
                y: at.y + 40.0 * u,
            },
        );
        match kind {
            Kind::Text => return self.start_text(at),
            Kind::Step => self.add_step(at),
            Kind::Pen => {
                let points = vec![from, at, to];
                self.add(Shape::Pen { points }, self.style(kind));
            }
            _ => {
                let shape = self.dragged(kind, from, to);
                self.add(shape, self.style(kind));
            }
        }
        self.commit(None);
    }

    fn add_step(&mut self, at: Point) {
        let shape = Shape::Step {
            at,
            number: self.next_step(),
            radius: self.options.step,
        };
        self.add(shape, self.style(Kind::Step));
    }

    /// A large hidden area that is being dragged. Working it out for every frame takes too long,
    /// so the canvas shows a plain area until the pointer is released.
    pub fn dragged_cover(&self) -> Option<(u64, Rect, Cover, Color)> {
        const LARGE: u64 = 200_000;
        let a = self.selected().filter(|_| self.gesture.is_some())?;
        match a.shape {
            Shape::Redact { area, cover }
                if u64::from(area.width) * u64::from(area.height) > LARGE =>
            {
                Some((a.id, area, cover, a.style.color))
            }
            _ => None,
        }
    }

    // Ending things.

    /// A drag or a text is in progress.
    pub fn is_busy(&self) -> bool {
        self.gesture.is_some() || self.typing.is_some()
    }

    /// Ends a drag or a text and keeps its result.
    pub fn finish_action(&mut self) {
        self.release();
        self.finish_text();
    }

    /// Ends one thing: the text, the drag, the crop, the selection, and last the tool. Returns
    /// false when there was nothing to end.
    pub fn escape(&mut self) -> bool {
        if self.typing.is_some() {
            self.finish_text();
        } else if self.gesture.take().is_some() {
            self.history.reset(&mut self.document);
            self.after_travel();
        } else if self.selected.is_some() {
            self.select(None);
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else {
            return false;
        }
        true
    }
}

fn step_number(a: &Annotation) -> Option<u32> {
    match a.shape {
        Shape::Step { number, .. } => Some(number),
        _ => None,
    }
}

fn is_blank(a: &Annotation) -> bool {
    matches!(&a.shape, Shape::Text { text, .. } if text.trim().is_empty())
}

/// Lets the crop use the handles of a box.
pub fn as_box(area: Rect) -> Annotation {
    Annotation {
        id: 0,
        shape: Shape::Box {
            area,
            filled: false,
        },
        style: Style::default(),
    }
}

#[cfg(test)]
mod tests;
