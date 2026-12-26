use super::*;
use spyglass_core::paths::Places;
use spyglass_ui_model::fakes::{self, FakeHotkeys, KeyPress};

fn session(folder: &std::path::Path, taken: &[&str]) -> (Session, KeyPress) {
    let places = Places {
        forced_data: Some(folder.into()),
        ..Places::default()
    };
    let paths = Paths::choose(&places).unwrap();
    let wake: Wake = Arc::new(|| {});
    let mut session = Session::new(paths, &fakes::services(), wake.clone());
    let (keys, press) = FakeHotkeys::new(taken);
    session.start_keys(Some(Box::new(|_| Ok(Box::new(keys)))), wake);
    (session, press)
}

#[test]
fn a_key_starts_a_capture() {
    let folder = tempfile::tempdir().unwrap();
    let (mut s, press) = session(folder.path(), &[]);
    s.start_up_message();
    assert!(!s.flow.panel_visible, "nothing to say");
    press.press("PrintScreen");
    assert!(s.news().is_empty() && !s.flow.is_idle());
}

#[test]
fn the_spare_key_is_kept_for_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let (mut s, _) = session(folder.path(), &["PrintScreen"]);
    s.start_up_message();
    assert!(s.flow.panel_visible);
    // The studio changes the file at the same time.
    let studio = Settings {
        show_panel: false,
        ..Settings::default()
    };
    let file = folder.path().join("settings.json");
    studio.save(&file).unwrap();
    s.panel_action(PanelAction::Fix(KeyFix::UseSpare));
    assert!(!Settings::load(&file).unwrap().show_panel);
    assert_eq!(
        s.flow.panel.as_ref().unwrap().status().1,
        "The capture key works"
    );
    let (s, _) = session(folder.path(), &["PrintScreen"]);
    assert_eq!(
        s.keys.working_key(CommandId::CaptureRegion),
        Some(SPARE_KEY)
    );
}

#[test]
fn unreadable_settings_are_reported_and_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.json");
    std::fs::write(&file, "{ broken").unwrap();
    let (mut s, _) = session(folder.path(), &["PrintScreen"]);
    s.start_up_message();
    assert_eq!(
        s.flow.panel.as_ref().unwrap().status().1,
        "Your settings are not in use"
    );
    s.fix_keys(KeyFix::UseSpare);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    assert!(s
        .answer(Question::Status)
        .0
        .note
        .unwrap()
        .contains("not saved"));
}

#[test]
fn quitting_asks_once_when_a_capture_is_only_in_memory() {
    let folder = tempfile::tempdir().unwrap();
    // Both places for captures are blocked.
    let blocked = folder.path().join("rescued captures");
    std::fs::write(&blocked, "in the way").unwrap();
    let settings = Settings {
        capture_folder: Some(blocked.clone()),
        ..Settings::default()
    };
    settings.save(&folder.path().join("settings.json")).unwrap();
    let (mut s, _) = session(folder.path(), &[]);
    let settle = |s: &mut Session| {
        while s.runner.is_busy() {
            s.news();
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    s.run(CommandId::CaptureAllScreens);
    settle(&mut s);
    assert!(s.flow.has_unsaved());
    assert!(s.run(CommandId::Quit).is_empty(), "first a warning");
    settle(&mut s);
    assert!(matches!(s.run(CommandId::Quit)[..], [Task::Quit]));

    // The disk works again before the user decides.
    s.run(CommandId::CaptureAllScreens);
    settle(&mut s);
    std::fs::remove_file(&blocked).unwrap();
    s.run(CommandId::CaptureAllScreens);
    settle(&mut s);
    assert!(!s.flow.has_unsaved());
    let notes = spyglass_core::inbox::Inbox::new(s.paths.inbox()).waiting();
    assert_eq!(notes.len(), 3, "also the earlier ones");
    assert!(matches!(s.run(CommandId::Quit)[..], [Task::Quit]));
}

#[test]
fn a_pause_for_recording_ends_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let (mut s, press) = session(folder.path(), &[]);
    s.answer(Question::PauseKeys);
    press.press("PrintScreen");
    s.news();
    assert!(s.flow.is_idle(), "no capture while recording");
    let (status, _) = s.answer(Question::PauseKeys);
    assert_eq!(status.recorded.as_deref(), Some("PrintScreen"));
    let now = Instant::now();
    assert!(s.watch_pause(now).is_some());
    // The studio is gone.
    assert_eq!(s.watch_pause(now + PAUSE), None);
    press.press("PrintScreen");
    s.news();
    assert!(!s.flow.is_idle());
}

#[test]
fn the_studio_can_ask_run_and_reload() {
    let folder = tempfile::tempdir().unwrap();
    let (mut s, press) = session(folder.path(), &[]);
    let (status, tasks) = s.answer(Question::Run(CommandId::OpenHome));
    assert!(matches!(tasks[..], [Task::OpenStudio(View::Home)]));
    assert_eq!(status.keys.len(), 4);
    assert_eq!(status.available.editor, studio::WINDOWS.editor);
    let mut changed = Settings {
        copy_after_capture: false,
        ..Settings::default()
    };
    changed.keys.region = Some("Ctrl+Shift+4".into());
    changed.save(&folder.path().join("settings.json")).unwrap();
    s.answer(Question::ReloadSettings);
    assert!(!s.flow.behaviour.copies);
    press.press("Ctrl+Shift+4");
    s.news();
    assert!(!s.flow.is_idle());
}

/// Everything between the key and the panel, with the real overlay and the real files. Only
/// the screen, the key and the clipboard are fakes.
#[test]
fn from_the_key_to_a_file_the_clipboard_and_the_history() {
    use crate::{demo, overlay::Overlay, text::Fonts};
    use spyglass_core::{inbox::Inbox, Rect};
    use spyglass_platform::{CaptureOptions, Frame, Monitor, ScreenCapture};
    use spyglass_ui_model::{
        fakes::{Copied, FakeClipboard},
        palette::LIGHT,
        selection::Outcome,
    };
    use winit::keyboard::ModifiersState;

    struct Harbour;
    impl ScreenCapture for Harbour {
        fn monitors(&self) -> Result<Vec<Monitor>> {
            Ok(demo::picture::monitors())
        }
        fn capture_desktop(&self, _: CaptureOptions) -> Result<Frame> {
            Ok(demo::picture::frame())
        }
    }
    fn settle(s: &mut Session) -> Vec<Task> {
        let end = Instant::now() + Duration::from_secs(60);
        let mut tasks = s.news();
        while s.runner.is_busy() {
            assert!(Instant::now() < end, "still busy");
            std::thread::sleep(Duration::from_millis(2));
            tasks.extend(s.news());
        }
        tasks.extend(s.news());
        tasks
    }

    let folder = tempfile::tempdir().unwrap();
    let places = Places {
        forced_data: Some(folder.path().join("data")),
        ..Places::default()
    };
    let paths = Paths::choose(&places).unwrap();
    let captures = folder.path().join("captures");
    let settings = Settings {
        capture_folder: Some(captures.clone()),
        ..Settings::default()
    };
    settings.save(&paths.settings_file()).unwrap();
    let clipboard = Arc::new(FakeClipboard::default());
    let services = Services {
        capture: Arc::new(Harbour),
        clipboard: clipboard.clone(),
        ..fakes::services()
    };
    let wake: Wake = Arc::new(|| {});
    let mut s = Session::new(paths.clone(), &services, wake.clone());
    let (keys, press) = FakeHotkeys::new(&[]);
    s.start_keys(Some(Box::new(|_| Ok(Box::new(keys)))), wake);

    press.press("PrintScreen");
    let shown = settle(&mut s).into_iter().find_map(|t| match t {
        Task::Show(Effect::ShowOverlay { frozen, mode }) => Some((frozen, mode)),
        _ => None,
    });
    let (frozen, mode) = shown.expect("the overlay opens");
    let fonts = Fonts::default();
    let mut overlay = Overlay::new(frozen.clone(), mode, s.available, &LIGHT, fonts);
    let none = ModifiersState::empty();
    overlay.pointer(0, 160.0, 320.0);
    overlay.press(true, none);
    overlay.pointer(0, 936.0, 652.0);
    let Outcome::Finished(choice) = overlay.press(false, none) else {
        panic!("letting go finishes the capture");
    };
    // The picture starts at the corner of the whole desktop, which is left of the main monitor.
    let (area, corner) = (choice.area, frozen.frame.area);
    assert!(corner.x < 0);
    let (x, y) = (area.x - corner.x, area.y - corner.y);
    let expected = (frozen.frame.image).crop(Rect::new(x, y, area.width, area.height));
    s.handle(Event::Chosen(choice));
    settle(&mut s);

    let file = s.flow.current().unwrap().file.clone().unwrap();
    assert!(file.starts_with(&captures), "{file:?}");
    let bytes = std::fs::read(&file).unwrap();
    let saved = spyglass_render::codec::decode(&bytes).unwrap();
    assert_eq!((saved.width(), saved.height()), (777, 333));
    assert!(expected == Some(saved), "the file holds the chosen pixels");
    let notes = Inbox::new(paths.inbox()).waiting();
    assert_eq!((notes.len(), &notes[0].1.path), (1, &file));
    assert_eq!(clipboard.content(), Some(Copied::Image(777, 333)));
    assert!(s.flow.panel_visible && s.flow.is_idle());
    assert_eq!(
        s.flow.panel.as_ref().unwrap().status().1,
        "Copied and saved"
    );
}

#[test]
fn the_studio_learns_whether_a_note_is_good_news() {
    let folder = tempfile::tempdir().unwrap();
    let (mut s, press) = session(folder.path(), &["PrintScreen"]);
    let mut after = |fix| {
        s.fix_keys(fix);
        let status = s.answer(Question::Status).0;
        (status.note.unwrap(), status.note_is_bad)
    };
    let (note, bad) = after(KeyFix::TryAgain);
    assert!(bad, "{note}");
    press.release_taken();
    let (note, bad) = after(KeyFix::TryAgain);
    assert!(!bad, "{note}");
}
