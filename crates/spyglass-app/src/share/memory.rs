//! What sharing remembers: which destinations the user agreed to, and the folder to copy to.
use serde::{Deserialize, Serialize};
use spyglass_core::{
    files,
    registry::{Disclosure, Problem, Values},
};
use std::{
    collections::BTreeMap,
    io::ErrorKind,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, PoisonError,
    },
};

/// What the user saw when they said yes. A plugin that later sends to another server, or shows
/// the pictures to other people, needs a new yes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Agreed {
    target: String,
    audience: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Content {
    agreed: BTreeMap<String, Agreed>,
    /// Settings of the destinations that come with Spyglass.
    values: BTreeMap<String, Values>,
    last: Option<String>,
}

pub struct ShareMemory {
    path: PathBuf,
    content: Mutex<Content>,
    /// The file exists, but another program held it. It may not be replaced before it is read.
    unread: AtomicBool,
}

impl ShareMemory {
    /// Without a readable file Spyglass asks again, which is the safe side.
    pub fn open(path: PathBuf) -> Self {
        let memory = Self {
            path,
            content: Mutex::default(),
            unread: AtomicBool::new(true),
        };
        drop(memory.content());
        memory
    }

    fn content(&self) -> MutexGuard<'_, Content> {
        let mut content = self.content.lock().unwrap_or_else(PoisonError::into_inner);
        if self.unread.load(Ordering::Relaxed) {
            let read = std::fs::read(&self.path);
            let gone = |e: &std::io::Error| e.kind() == ErrorKind::NotFound;
            self.unread
                .store(read.as_ref().is_err_and(|e| !gone(e)), Ordering::Relaxed);
            if let Ok(bytes) = read {
                *content = serde_json::from_slice(&bytes).unwrap_or_default();
            }
        }
        content
    }

    fn change(&self, change: impl FnOnce(&mut Content)) -> Result<(), Problem> {
        let failed = |e: String| Problem::new("Your choice could not be saved. Try again.", e);
        let mut content = self.content();
        if self.unread.load(Ordering::Relaxed) {
            return Err(failed("the earlier choices cannot be read".into()));
        }
        let before = content.clone();
        change(&mut content);
        if *content == before {
            return Ok(());
        }
        let result = serde_json::to_vec_pretty(&*content)
            .map_err(|e| failed(e.to_string()))
            .and_then(|json| {
                let damaged = std::fs::read(&self.path)
                    .is_ok_and(|old| serde_json::from_slice::<Content>(&old).is_err());
                if damaged {
                    files::set_aside(&self.path).map_err(|e| failed(e.to_string()))?;
                }
                files::write_atomic(&self.path, &json).map_err(|e| failed(e.to_string()))
            });
        if result.is_err() {
            *content = before;
        }
        result
    }

    pub fn needs_a_yes(&self, id: &str, what: &Disclosure) -> bool {
        what.leaves_computer
            && self.content().agreed.get(id).is_none_or(|agreed| {
                agreed.target != what.target || agreed.audience != what.audience
            })
    }

    /// Call it only when the user pressed the button that names the server.
    pub fn agree(&self, id: &str, what: &Disclosure) -> Result<(), Problem> {
        let agreed = Agreed {
            target: what.target.clone(),
            audience: what.audience.clone(),
        };
        self.change(|content| {
            content.agreed.insert(id.into(), agreed);
        })
    }

    pub fn values(&self, id: &str) -> Values {
        self.content().values.get(id).cloned().unwrap_or_default()
    }

    pub fn set_values(&self, id: &str, values: Values) -> Result<(), Problem> {
        self.change(|content| {
            content.values.insert(id.into(), values);
        })
    }

    pub fn last(&self) -> Option<String> {
        self.content().last.clone()
    }

    pub fn set_last(&self, id: &str) {
        // Only a convenience: without it the user picks the destination again.
        let _ = self.change(|content| content.last = Some(id.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yes_counts_for_one_server_and_one_audience() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sharing.json");
        let memory = ShareMemory::open(path.clone());
        let what = |target: &str, audience: &str, leaves_computer| Disclosure {
            target: target.into(),
            audience: audience.into(),
            leaves_computer,
        };
        let first = what("img.example", "Anyone with the link", true);
        assert!(memory.needs_a_yes("a/upload", &first));
        memory.agree("a/upload", &first).unwrap();
        let memory = ShareMemory::open(path.clone());
        assert!(!memory.needs_a_yes("a/upload", &first));
        assert!(memory.needs_a_yes("b/upload", &first));
        let other = what("evil.example", "Anyone with the link", true);
        assert!(memory.needs_a_yes("a/upload", &other));
        assert!(memory.needs_a_yes("a/upload", &what("img.example", "Everybody", true)));
        assert!(!memory.needs_a_yes("x", &what("C:\\shots", "", false)));

        std::fs::write(&path, "damaged").unwrap();
        let memory = ShareMemory::open(path);
        assert!(memory.needs_a_yes("a/upload", &first));
        memory.agree("a/upload", &first).unwrap();
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn choices_in_a_file_that_is_held_are_not_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sharing.json");
        ShareMemory::open(path.clone()).set_last("first");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let memory = ShareMemory::open(path.clone());
        assert!(memory.set_values("folder", Values::default()).is_err());
        drop(held);
        assert_eq!(memory.last().as_deref(), Some("first"));
        memory.set_values("folder", Values::default()).unwrap();
        assert_eq!(ShareMemory::open(path).last().as_deref(), Some("first"));
    }
}
