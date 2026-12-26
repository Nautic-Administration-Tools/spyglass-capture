//! Undo and redo. An edit is a short list, so each step keeps a whole copy.
use super::Edit;

const KEPT: usize = 200;

#[derive(Clone, Debug)]
pub struct History {
    now: Edit,
    before: Vec<Edit>,
    after: Vec<Edit>,
}

impl History {
    pub fn new(edit: Edit) -> Self {
        Self {
            now: edit,
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    pub fn edit(&self) -> &Edit {
        &self.now
    }

    /// Changes the edit as one step. A change that changes nothing is no step.
    pub fn change<T>(&mut self, change: impl FnOnce(&mut Edit) -> T) -> T {
        let old = self.now.clone();
        let result = change(&mut self.now);
        if old != self.now {
            self.before.push(old);
            self.after.clear();
            if self.before.len() > KEPT {
                self.before.remove(0);
            }
        }
        result
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.after.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(old) = self.before.pop() {
            self.after.push(std::mem::replace(&mut self.now, old));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.after.pop() {
            self.before.push(std::mem::replace(&mut self.now, next));
        }
    }
}
