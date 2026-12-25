//! Undo and redo. Snapshots share the shapes that did not change, so a step costs little.
use spyglass_core::{
    document::{Annotation, Document, Shape},
    Rect,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

/// Thousands of steps for normal work. Long pen strokes use the most.
const LIMIT: usize = 32 * 1024 * 1024;

/// Changes with the same key right after each other are one step, such as repeated nudges.
pub type Merge = (&'static str, u64);

#[derive(Clone, Debug)]
struct Snapshot {
    shapes: Vec<Arc<Annotation>>,
    crop: Option<Rect>,
    /// Bytes that this snapshot added.
    cost: usize,
}

impl Snapshot {
    fn new(document: &Document, earlier: &[Arc<Annotation>]) -> Self {
        let known: HashMap<u64, &Arc<Annotation>> = earlier.iter().map(|a| (a.id, a)).collect();
        let mut cost = size_of::<Self>() + document.annotations.len() * size_of::<usize>();
        let shapes = document.annotations.iter().map(|a| match known.get(&a.id) {
            Some(same) if ***same == *a => Arc::clone(same),
            _ => {
                cost += size_of::<Annotation>();
                cost += match &a.shape {
                    Shape::Pen { points } => size_of_val(points.as_slice()),
                    Shape::Text { text, .. } => text.len(),
                    _ => 0,
                };
                Arc::new(a.clone())
            }
        });
        let shapes = shapes.collect();
        Self {
            shapes,
            crop: document.crop,
            cost,
        }
    }

    fn is(&self, document: &Document) -> bool {
        self.crop == document.crop
            && self.shapes.len() == document.annotations.len()
            && self
                .shapes
                .iter()
                .zip(&document.annotations)
                .all(|(a, b)| **a == *b)
    }

    fn restore(&self, document: &mut Document) {
        document.annotations = self.shapes.iter().map(|a| (**a).clone()).collect();
        document.crop = self.crop;
    }
}

pub struct History {
    past: VecDeque<Snapshot>,
    now: Snapshot,
    future: Vec<Snapshot>,
    merge: Option<Merge>,
    cost: usize,
    limit: usize,
}

impl History {
    pub fn new(document: &Document) -> Self {
        Self::with_limit(document, LIMIT)
    }

    pub fn with_limit(document: &Document, limit: usize) -> Self {
        Self {
            past: VecDeque::new(),
            now: Snapshot::new(document, &[]),
            future: Vec::new(),
            merge: None,
            cost: 0,
            limit,
        }
    }

    /// Makes the document the current state. Returns false when nothing changed.
    pub fn record(&mut self, document: &Document, merge: Option<Merge>) -> bool {
        if self.now.is(document) {
            return false;
        }
        let next = Snapshot::new(document, &self.now.shapes);
        let before = std::mem::replace(&mut self.now, next);
        self.cost -= self.future.drain(..).map(|s| s.cost).sum::<usize>();
        if merge.is_none() || merge != self.merge {
            self.cost += before.cost;
            self.past.push_back(before);
        }
        self.merge = merge;
        while self.cost > self.limit {
            let Some(oldest) = self.past.pop_front() else {
                break;
            };
            self.cost -= oldest.cost;
        }
        true
    }

    /// The next change starts a new step, whatever its key.
    pub fn seal(&mut self) {
        self.merge = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self, document: &mut Document) -> bool {
        let Some(before) = self.past.pop_back() else {
            return false;
        };
        self.cost -= before.cost;
        let after = std::mem::replace(&mut self.now, before);
        self.cost += after.cost;
        self.future.push(after);
        self.merge = None;
        self.now.restore(document);
        true
    }

    pub fn redo(&mut self, document: &mut Document) -> bool {
        let Some(after) = self.future.pop() else {
            return false;
        };
        self.cost -= after.cost;
        let before = std::mem::replace(&mut self.now, after);
        self.cost += before.cost;
        self.past.push_back(before);
        self.merge = None;
        self.now.restore(document);
        true
    }

    /// Puts back the current state, for a drag that was cancelled.
    pub fn reset(&self, document: &mut Document) {
        self.now.restore(document);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::{document::Style, Point};

    fn stroke(id: u64, points: usize) -> Annotation {
        Annotation {
            id,
            shape: Shape::Pen {
                points: vec![Point::default(); points],
            },
            style: Style::default(),
        }
    }

    #[test]
    fn steps_go_back_and_forward() {
        let mut d = Document::default();
        let mut h = History::new(&d);
        assert!(!h.record(&d, None));
        for id in 1..=3 {
            d.annotations.push(stroke(id, 2));
            assert!(h.record(&d, None));
        }
        assert!(h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(d.annotations.len(), 1);
        assert!(h.redo(&mut d));
        assert_eq!(d.annotations.len(), 2);
        d.crop = Some(Rect::new(0, 0, 5, 5));
        h.record(&d, None);
        assert!(!h.can_redo(), "a new change ends redo");
        assert!(h.undo(&mut d));
        assert_eq!(d.crop, None);
    }

    #[test]
    fn repeated_changes_become_one_step() {
        let mut d = Document::default();
        d.annotations.push(stroke(1, 1));
        let start = d.clone();
        let mut h = History::new(&d);
        let nudge = |d: &mut Document, h: &mut History| {
            d.annotations[0].style.width += 1.0;
            h.record(d, Some(("width", 1)));
        };
        nudge(&mut d, &mut h);
        nudge(&mut d, &mut h);
        h.seal();
        nudge(&mut d, &mut h);
        assert!(h.undo(&mut d));
        assert_eq!(d.annotations[0].style.width, 6.0);
        assert!(h.undo(&mut d));
        assert_eq!(d, start);
        assert!(!h.can_undo());
    }

    #[test]
    fn memory_has_a_limit_and_unchanged_shapes_are_shared() {
        let mut d = Document::default();
        d.annotations.push(stroke(0, 100_000));
        let mut h = History::with_limit(&d, 1_000_000);
        for id in 1..200 {
            d.annotations.push(stroke(id, 1));
            h.record(&d, None);
        }
        assert_eq!(h.past.len(), 199, "the long stroke counts once");
        for id in 200..240 {
            d.annotations.push(stroke(id, 10_000));
            h.record(&d, None);
        }
        assert!(h.cost <= 1_000_000);
        assert!(h.past.len() < 30);
        while h.undo(&mut d) {}
        while h.redo(&mut d) {}
        assert_eq!(d.annotations.len(), 240);
        assert_eq!(h.cost, h.past.iter().map(|s| s.cost).sum::<usize>());
    }
}
