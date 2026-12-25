//! Deleting, copying and stacking the selected shape.
use super::{step_number, Session};
use crate::tools::Tool;
use spyglass_core::document::{Annotation, Shape};
use spyglass_render::edit;

impl Session {
    pub fn delete(&mut self) -> bool {
        self.finish_action();
        let Some(index) = self.index() else {
            return false;
        };
        let gone = self.document.annotations.remove(index);
        if let Some(number) = step_number(&gone) {
            self.close_gap(number);
        }
        self.select(None);
        self.commit(None);
        true
    }

    /// Later steps count one down, unless another step has the same number.
    fn close_gap(&mut self, gone: u32) {
        let all = &mut self.document.annotations;
        if all.iter().filter_map(step_number).any(|n| n == gone) {
            return;
        }
        for a in all {
            if let Shape::Step { number, .. } = &mut a.shape {
                if *number > gone {
                    *number -= 1;
                }
            }
        }
    }

    pub fn copy_shape(&mut self) -> bool {
        self.finish_action();
        let Some(a) = self.selected().cloned() else {
            return false;
        };
        self.held = Some((a, 0));
        true
    }

    pub fn can_paste(&self) -> bool {
        self.held.is_some()
    }

    pub fn paste(&mut self) -> bool {
        self.finish_action();
        let Some((shape, times)) = &mut self.held else {
            return false;
        };
        *times += 1;
        let (shape, times) = (shape.clone(), *times);
        self.place_copy(&shape, times);
        true
    }

    pub fn duplicate(&mut self) -> bool {
        self.finish_action();
        let Some(a) = self.selected().cloned() else {
            return false;
        };
        self.place_copy(&a, 1);
        true
    }

    fn place_copy(&mut self, a: &Annotation, times: u32) {
        let away = 16.0 * self.sizes.unit * times as f32;
        let mut copy = self.reachable(edit::moved(a, away, away));
        if let Shape::Step { number, .. } = &mut copy.shape {
            *number = self.next_step();
        }
        if self.tool == Tool::Crop {
            self.tool = Tool::Select;
        }
        self.add(copy.shape, copy.style);
        self.commit(None);
    }

    /// Whether the selected shape can move to the front or the back. Covers are always below
    /// everything else, so their order does not matter.
    pub fn can_order(&self, front: bool) -> bool {
        let Some(i) = self.index() else { return false };
        let all = &self.document.annotations;
        let other = if front { &all[i + 1..] } else { &all[..i] };
        !matches!(all[i].shape, Shape::Redact { .. })
            && other
                .iter()
                .any(|a| !matches!(a.shape, Shape::Redact { .. }))
    }

    pub fn order(&mut self, front: bool) {
        self.finish_action();
        let Some(index) = self.index() else { return };
        let a = self.document.annotations.remove(index);
        let to = if front {
            self.document.annotations.len()
        } else {
            0
        };
        self.document.annotations.insert(to, a);
        self.commit(None);
    }
}
