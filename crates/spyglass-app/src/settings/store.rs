//! The settings in memory and their file. Two programs write that file, so saving changes only
//! what was changed here.
use serde_json::Value;
use spyglass_core::settings::{set_aside, Settings, SettingsError};
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

struct Kept {
    /// As the file was when it was last read or written here.
    file: Settings,
    now: Settings,
    problem: Option<SettingsError>,
}

pub struct SettingsStore {
    path: PathBuf,
    kept: Mutex<Kept>,
}

fn read(path: &std::path::Path) -> Kept {
    let (settings, problem) = match Settings::load(path) {
        Ok(settings) => (settings, None),
        Err(problem) => (Settings::default(), Some(problem)),
    };
    Kept {
        file: settings.clone(),
        now: settings,
        problem,
    }
}

impl SettingsStore {
    pub fn open(path: PathBuf) -> Self {
        Self {
            kept: Mutex::new(read(&path)),
            path,
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> Settings {
        self.kept().now.clone()
    }

    /// Why the file cannot be used. Until that is solved, nothing is written.
    pub fn problem(&self) -> Option<SettingsError> {
        self.kept().problem.clone()
    }

    pub fn change(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.kept().now);
    }

    pub fn is_saved(&self) -> bool {
        let kept = self.kept();
        kept.file == kept.now || kept.problem.is_some()
    }

    /// Takes over what the other program wrote, and keeps changes that were not saved yet.
    pub fn refresh(&self) {
        let new = read(&self.path);
        let mut kept = self.kept();
        kept.now = match new.problem {
            None => join(&kept.file, &kept.now, &new.file),
            Some(_) => new.now,
        };
        kept.file = new.file;
        kept.problem = new.problem;
    }

    /// Writes the changes into the newest version of the file. Waits for the disk.
    pub fn save(&self) -> Result<(), SettingsError> {
        let (file, now) = {
            let kept = self.kept();
            (kept.file.clone(), kept.now.clone())
        };
        let newest = Settings::load(&self.path).and_then(|newest| {
            let joined = join(&file, &now, &newest);
            joined.save(&self.path)?;
            Settings::load(&self.path)
        });
        let mut kept = self.kept();
        match newest {
            Ok(newest) => {
                // Something may have changed while the disk was busy.
                kept.now = join(&now, &kept.now, &newest);
                kept.file = newest;
                Ok(())
            }
            Err(problem) => {
                if !matches!(problem, SettingsError::CannotSave { .. }) {
                    kept.problem = Some(problem.clone());
                }
                Err(problem)
            }
        }
    }

    /// Only after the user chose it. Returns where the old file is now.
    pub fn start_fresh(&self) -> Result<PathBuf, SettingsError> {
        let backup = set_aside(&self.path)?;
        *self.kept() = read(&self.path);
        Ok(backup)
    }
}

/// `newest` with the differences between `before` and `after`.
fn join(before: &Settings, after: &Settings, newest: &Settings) -> Settings {
    let json = |settings| serde_json::to_value(settings).unwrap_or_default();
    let mut result = json(newest);
    carry(&json(before), &json(after), &mut result);
    serde_json::from_value(result).unwrap_or_else(|_| after.clone())
}

fn carry(before: &Value, after: &Value, into: &mut Value) {
    if before == after {
        return;
    }
    if let (Value::Object(before), Value::Object(after), Value::Object(into)) =
        (before, after, &mut *into)
    {
        for (name, after) in after {
            let old = before.get(name).unwrap_or(&Value::Null);
            carry(old, after, into.entry(name.as_str()).or_insert(Value::Null));
        }
        return;
    }
    *into = after.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::settings::Theme;

    fn store() -> (tempfile::TempDir, SettingsStore) {
        let folder = tempfile::tempdir().unwrap();
        let store = SettingsStore::open(folder.path().join("settings.json"));
        (folder, store)
    }

    #[test]
    fn both_programs_keep_what_the_other_one_changed() {
        let (_folder, store) = store();
        store.change(|s| s.theme = Theme::Dark);
        assert!(!store.is_saved());
        // The resident moves the capture key at the same time.
        let mut other = Settings::default();
        other.keys.region = Some("Ctrl+Shift+PrintScreen".into());
        other.save(&store.path).unwrap();
        store.save().unwrap();
        let file = Settings::load(&store.path).unwrap();
        assert_eq!(file.theme, Theme::Dark);
        assert_eq!(file.keys, other.keys);
        assert_eq!(store.get(), file);
        assert!(store.is_saved());

        let mut other = file;
        other.show_panel = false;
        other.save(&store.path).unwrap();
        store.change(|s| s.advanced.panel_seconds = 20);
        store.refresh();
        let now = store.get();
        assert!(!now.show_panel && now.advanced.panel_seconds == 20);
        assert!(!store.is_saved());
    }

    #[test]
    fn an_unreadable_file_stays_until_the_user_decides() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        std::fs::write(&path, "{ broken").unwrap();
        let store = SettingsStore::open(path.clone());
        assert!(store.problem().is_some());
        store.change(|s| s.theme = Theme::Dark);
        assert!(store.save().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
        let backup = store.start_fresh().unwrap();
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "{ broken");
        assert_eq!(store.problem(), None);
        store.change(|s| s.theme = Theme::Dark);
        store.save().unwrap();
        assert_eq!(Settings::load(&path).unwrap().theme, Theme::Dark);
    }
}
