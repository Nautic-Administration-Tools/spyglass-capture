//! Saving a correction: only what the user changed, on top of the result as it is at that moment.
//! An assistant or another window may have changed something else in the meantime.
use spyglass_core::ai::{Reading, ResultStore, Shown};
use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

/// What the user asked for besides typing, such as "Looks right".
pub(super) type Change = Box<dyn FnOnce(&mut Reading) + Send>;

/// What reached the disk already. Saves run on several threads, and this keeps them in order.
pub(super) struct Written {
    /// The number of the last change that is there.
    changes: u64,
    /// What later changes are compared with.
    base: Shown,
}

pub(super) type Order = Arc<Mutex<Written>>;

pub(super) fn order(base: Shown) -> Order {
    Arc::new(Mutex::new(Written { changes: 0, base }))
}

/// One save. `typed` is what the panel shows after so many changes.
pub(super) struct Save {
    pub results: ResultStore,
    pub id: String,
    pub order: Order,
    pub typed: Option<(u64, Shown)>,
    pub change: Option<Change>,
}

impl Save {
    pub fn run(self) -> io::Result<Reading> {
        // Held until the file is there, so a later save waits for this one.
        let mut written = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        // A save that comes late has nothing that the one before it did not have.
        let typed = self.typed.filter(|(n, _)| *n > written.changes);
        let base = &written.base;
        let result = self.results.change(&self.id, |result| {
            if let Some((_, mine)) = &typed {
                let shown = merged(base, mine, result.shown());
                correct(result, shown);
            }
            if let Some(change) = self.change {
                change(result);
            }
        })?;
        if let Some((changes, mine)) = typed {
            *written = Written {
                changes,
                base: mine,
            };
        }
        Ok(result)
    }
}

/// What the user wrote counts from now on. What the machine found stays beside it.
fn correct(result: &mut Reading, mut shown: Shown) {
    shown.tidy_tags();
    result.corrected = (shown != result.found).then_some(shown);
}

/// `now` with what differs between `base` and `mine`.
fn merged(base: &Shown, mine: &Shown, now: &Shown) -> Shown {
    fn one<T: Clone + PartialEq>(base: &T, mine: &T, now: &mut T) {
        if base != mine {
            now.clone_from(mine);
        }
    }
    let mut out = now.clone();
    one(&base.title, &mine.title, &mut out.title);
    one(&base.category, &mine.category, &mut out.category);
    one(&base.application, &mine.application, &mut out.application);
    one(&base.description, &mine.description, &mut out.description);
    out.tags
        .retain(|t| mine.tags.contains(t) || !base.tags.contains(t));
    let new = mine.tags.iter().filter(|t| !base.tags.contains(t));
    out.tags.extend(new.cloned());
    for page in &mine.pages {
        let before = base.pages.iter().find(|p| p.number == page.number);
        if before.is_some_and(|b| b.blocks == page.blocks) {
            continue;
        }
        match out.pages.iter_mut().find(|p| p.number == page.number) {
            Some(there) => there.blocks.clone_from(&page.blocks),
            None => out.pages.push(page.clone()),
        }
    }
    for field in &mine.fields {
        if base.fields.contains(field) {
            continue;
        }
        match out.fields.iter_mut().find(|f| f.name == field.name) {
            Some(there) => there.value.clone_from(&field.value),
            None => out.fields.push(field.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::ai::{result::Field, Page};

    fn start() -> (tempfile::TempDir, ResultStore, String, Shown) {
        let folder = tempfile::tempdir().unwrap();
        let store = ResultStore::new(folder.path());
        let id = store.add(&folder.path().join("a.png")).unwrap().id;
        let field = |name: &str| Field {
            name: name.into(),
            value: "old".into(),
        };
        let found = Shown {
            title: "Old".into(),
            tags: vec!["harbour".into(), "berth".into()],
            pages: [1, 2]
                .map(|number| Page {
                    number,
                    ..Page::default()
                })
                .to_vec(),
            fields: vec![field("ship"), field("date")],
            ..Shown::default()
        };
        let result = store.change(&id, |r| r.found = found).unwrap();
        (folder, store, id, result.found)
    }

    fn text(text: &str) -> Vec<spyglass_core::ai::Block> {
        spyglass_core::ai::output::markdown::read(text)
    }

    #[test]
    fn what_somebody_else_changed_stays() {
        let (_folder, results, id, base) = start();
        results
            .change(&id, |r| {
                let mut theirs = r.shown().clone();
                theirs.tags = vec!["harbour".into(), "berth".into(), "friday".into()];
                theirs.description = "Theirs".into();
                theirs.pages[1].blocks = text("Theirs");
                theirs.fields[1].value = "theirs".into();
                r.corrected = Some(theirs);
            })
            .unwrap();
        let mut mine = base.clone();
        mine.title = "Mine".into();
        mine.tags = vec!["harbour".into(), "mine".into()];
        mine.pages[0].blocks = text("Mine");
        mine.fields[0].value = "mine".into();
        let save = Save {
            results,
            id,
            order: order(base),
            typed: Some((1, mine)),
            change: None,
        };
        let result = save.run().unwrap();
        let shown = result.shown();
        assert_eq!(
            (&*shown.title, &*shown.description),
            ("Mine", "Theirs"),
            "{shown:?}"
        );
        assert_eq!(shown.tags, ["harbour", "friday", "mine"]);
        assert_eq!(shown.pages[0].blocks, text("Mine"));
        assert_eq!(shown.pages[1].blocks, text("Theirs"));
        assert_eq!(shown.fields[0].value, "mine");
        assert_eq!(shown.fields[1].value, "theirs");
        assert_eq!(result.found.title, "Old");
    }

    #[test]
    fn a_save_that_comes_late_does_not_bring_back_what_was_taken_away() {
        let (_folder, results, id, base) = start();
        let order = order(base.clone());
        let save = |changes, tags: &[&str]| {
            let mut mine = base.clone();
            mine.tags = tags.iter().map(|t| (*t).to_owned()).collect();
            Save {
                results: results.clone(),
                id: id.clone(),
                order: order.clone(),
                typed: Some((changes, mine)),
                change: None,
            }
        };
        save(1, &["harbour", "berth", "new"]).run().unwrap();
        // The new tag was not there at the start, and is gone again.
        save(3, &["harbour", "berth"]).run().unwrap();
        let late = save(2, &["harbour", "berth", "new"]).run().unwrap();
        assert_eq!(late.shown().tags, ["harbour", "berth"]);
        assert_eq!(late.corrected, None);
    }
}
