//! "Start with Windows" with a made-up system. The real registry is never touched.
use super::*;
use anyhow::Result;
use spyglass_core::paths::{Paths, Places};
use spyglass_ui_model::{backend::Wake, fakes, studio::Question};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) entry: Mutex<Option<String>>,
    pub(crate) disabled: Mutex<bool>,
    writes: Mutex<u32>,
}

impl SignInStart for Fake {
    fn entry(&self) -> Result<Option<String>> {
        Ok(self.entry.lock().unwrap().clone())
    }
    fn set_entry(&self, command: &str) -> Result<()> {
        *self.writes.lock().unwrap() += 1;
        *self.entry.lock().unwrap() = Some(command.into());
        Ok(())
    }
    fn remove_entry(&self) -> Result<()> {
        *self.entry.lock().unwrap() = None;
        Ok(())
    }
    fn disabled_by_user(&self) -> Result<bool> {
        Ok(*self.disabled.lock().unwrap())
    }
    fn enable(&self) -> Result<()> {
        *self.disabled.lock().unwrap() = false;
        Ok(())
    }
}

const OURS: &str = "\"C:\\new\\spyglass.exe\" --background";

fn save(folder: &Path, on: bool) {
    let settings = Settings {
        start_with_system: on,
        ..Settings::default()
    };
    settings.save(&folder.join("settings.json")).unwrap();
}

fn session(folder: &Path, system: &Arc<Fake>) -> Session {
    let places = Places {
        forced_data: Some(folder.into()),
        ..Places::default()
    };
    let wake: Wake = Arc::new(|| {});
    let mut s = Session::new(Paths::choose(&places).unwrap(), &fakes::services(), wake);
    s.use_sign_in(system.clone(), Path::new("C:\\new\\spyglass.exe"));
    s
}

#[test]
fn the_entry_follows_the_setting_and_an_older_folder() {
    let folder = tempfile::tempdir().unwrap();
    let system = Arc::new(Fake::default());
    save(folder.path(), true);
    *system.entry.lock().unwrap() = Some("\"C:\\old\\spyglass.exe\" --background".into());
    let mut s = session(folder.path(), &system);
    assert_eq!(system.entry().unwrap().as_deref(), Some(OURS));
    assert_eq!(s.starts_with_system(), Some(true));
    s.reload_settings();
    assert_eq!(*system.writes.lock().unwrap(), 1, "nothing to change");
    save(folder.path(), false);
    s.reload_settings();
    assert_eq!(system.entry().unwrap(), None);
    assert_eq!(s.starts_with_system(), Some(false));
}

#[test]
fn a_switch_off_in_task_manager_stays_until_the_user_asks_again() {
    let folder = tempfile::tempdir().unwrap();
    let system = Arc::new(Fake::default());
    *system.disabled.lock().unwrap() = true;
    save(folder.path(), true);
    let mut s = session(folder.path(), &system);
    assert!(*system.disabled.lock().unwrap());
    assert_eq!(s.starts_with_system(), Some(false));
    let problem = s.answer(Question::Status).0.start_with_system_problem;
    assert!(problem.unwrap().contains("Task Manager"));
    s.reload_settings();
    assert!(*system.disabled.lock().unwrap(), "saving something else");
    // Off and on again, as in the studio.
    save(folder.path(), false);
    s.reload_settings();
    save(folder.path(), true);
    s.reload_settings();
    assert_eq!(s.starts_with_system(), Some(true));
    assert_eq!(s.answer(Question::Status).0.start_with_system_problem, None);
}

#[test]
fn the_tray_line_saves_the_setting_and_shows_the_real_state() {
    let folder = tempfile::tempdir().unwrap();
    let system = Arc::new(Fake::default());
    let mut s = session(folder.path(), &system);
    let file = folder.path().join("settings.json");
    s.toggle_start_with_system();
    assert!(Settings::load(&file).unwrap().start_with_system);
    assert_eq!(s.starts_with_system(), Some(true));
    // Switched off in Task Manager while running: the line is unchecked, and a click asks again.
    *system.disabled.lock().unwrap() = true;
    s.look_at_sign_in();
    assert_eq!(s.starts_with_system(), Some(false));
    s.toggle_start_with_system();
    assert_eq!(s.starts_with_system(), Some(true));
    s.toggle_start_with_system();
    assert!(!Settings::load(&file).unwrap().start_with_system);
    assert_eq!(system.entry().unwrap(), None);
}

#[test]
fn an_unreadable_settings_file_is_left_alone_and_so_is_the_system() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.json");
    std::fs::write(&file, "{ broken").unwrap();
    let system = Arc::new(Fake::default());
    *system.entry.lock().unwrap() = Some(OURS.into());
    let mut s = session(folder.path(), &system);
    s.toggle_start_with_system();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    assert_eq!(system.entry().unwrap().as_deref(), Some(OURS));
}
