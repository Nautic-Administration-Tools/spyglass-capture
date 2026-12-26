//! Made-up jobs and recordings in temporary folders. No worker is started and nothing is read.
use super::*;
use crate::{panel, text::Fonts, widgets::Attention};
use spyglass_core::{
    ai::{Format, Segment, SpeechModel, Work},
    paths::{Paths, Places},
};
use spyglass_ui_model::{
    backend::Wake,
    commands::Available,
    fakes,
    flow::panel_state::PanelAction,
    palette::{DARK, LIGHT},
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

static SCANNED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn session(folder: &Path) -> Session {
    let places = Places {
        forced_data: Some(folder.join("data")),
        ..Places::default()
    };
    let wake: Wake = Arc::new(|| {});
    let mut s = Session::new(Paths::choose(&places).unwrap(), &fakes::services(), wake);
    s.ai.start_work = || Ok(());
    s.ai.start_scan = |folder| {
        SCANNED.lock().unwrap().push(folder.to_owned());
        Ok(())
    };
    s
}

fn until(s: &mut Session, what: &str, done: impl Fn(&Session) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(s) {
        assert!(Instant::now() < end, "{what}");
        s.news();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn words(s: &Session) -> (String, String, Vec<String>) {
    let panel = s.flow.panel.as_ref().unwrap();
    let (_, title, body) = panel.status();
    let buttons = panel.buttons.iter().map(|(_, l)| l.clone()).collect();
    (title, body, buttons)
}

fn title(s: &Session) -> String {
    match s.flow.panel.is_some() && s.flow.panel_visible {
        true => words(s).0,
        false => String::new(),
    }
}

/// Ends a job as the worker does. Returns the file of its result.
fn end(s: &Session, work: Work, problem: Option<&str>, earlier: Option<&Path>) -> String {
    let queue = Queue::new(s.paths.ai());
    let results = ResultStore::new(s.paths.ai());
    let file = work.file.clone();
    let id = queue.add(work).unwrap();
    let mut job = queue.claim(&id).unwrap().unwrap();
    let result = results.add(&file).unwrap();
    results
        .change(&result.id, |r| {
            r.found.segments = vec![Segment {
                text: "Berth four is free on Monday.".into(),
                ..Segment::default()
            }];
            r.earlier_name = earlier.map(Path::to_owned);
        })
        .unwrap();
    job.done.result = Some(result.id.clone());
    match problem {
        Some(problem) => queue.fail(job, problem).unwrap(),
        None => queue.finish(job).unwrap(),
    }
    result.id
}

fn transcript(file: &Path) -> Work {
    Work {
        file: file.to_owned(),
        want: vec![Want::Transcript],
        ..Work::default()
    }
}

fn press(s: &mut Session, label: &str) -> Vec<Task> {
    let at = words(s).2.iter().position(|l| l == label).expect(label);
    s.panel_action(PanelAction::Notice(at))
}

/// With `SPYGLASS_SHOTS` set to a folder, pictures of the panel are written there.
fn picture(s: &Session, name: &str) {
    let Some(folder) = std::env::var_os("SPYGLASS_SHOTS") else {
        return;
    };
    let fonts = Fonts::default();
    let state = s.flow.panel.as_ref().unwrap();
    for (look, palette) in [("light", &LIGHT), ("dark", &DARK)] {
        let drawn = panel::draw(
            state,
            Available::ALL,
            Attention::default(),
            &fonts,
            palette,
            1.5,
        );
        let path = PathBuf::from(&folder).join(format!("notice-{name}-{look}.png"));
        drawn.pixmap.save_png(path).unwrap();
    }
}

#[test]
fn a_finished_transcript_is_told_for_a_while_and_its_name_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session(dir.path());
    s.use_ai();
    let (old, new) = (
        dir.path().join("2026-12-26 04.39.m4a"),
        dir.path().join("2026-12-26 04.39 Planning of berth 4.m4a"),
    );
    std::fs::write(&new, "sound").unwrap();
    let sources = dir
        .path()
        .join("2026-12-26 04.39 Planning of berth 4 sources");
    std::fs::create_dir(&sources).unwrap();
    let id = end(&s, transcript(&new), None, Some(&old));
    until(&mut s, "told", |s| title(s) == "Transcript ready");
    let (_, body, buttons) = words(&s);
    assert_eq!(
        body,
        "Now named “2026-12-26 04.39 Planning of berth 4.m4a”."
    );
    assert_eq!(buttons, ["Show in editor", "Copy text", "Undo name"]);
    let panel = s.flow.panel.as_ref().unwrap();
    assert_eq!(panel.closes_after, Some(std::time::Duration::from_secs(30)));
    assert!(!panel.stays());
    picture(&s, "ready");

    press(&mut s, "Copy text");
    assert_eq!(title(&s), "Text copied");
    press(&mut s, "Undo name");
    assert!(old.is_file() && !new.exists());
    assert!(dir.path().join("2026-12-26 04.39 sources").is_dir());
    let result = ResultStore::new(s.paths.ai()).get(&id).unwrap();
    assert_eq!((result.original, result.earlier_name), (old, Some(new)));
    assert_eq!(words(&s).2, ["Show in editor", "Copy text"]);

    let tasks = press(&mut s, "Show in editor");
    assert!(matches!(&tasks[..], [Task::OpenStudio(View::Edit(_))]));
    assert!(!s.flow.panel_visible);
}

#[test]
fn many_files_share_a_notice_and_those_not_asked_by_hand_share_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session(dir.path());
    s.use_ai();
    for n in 0..3 {
        let work = Work {
            beside: Some(Format::Md),
            ..transcript(&dir.path().join(format!("call {n}.m4a")))
        };
        end(&s, work, None, None);
    }
    for n in 0..2 {
        let work = Work {
            asked: Asked::Automatic,
            ..transcript(&dir.path().join(format!("folder {n}.m4a")))
        };
        end(&s, work, None, None);
    }
    until(&mut s, "told", |s| {
        title(s) == "Text saved beside the files"
    });
    assert_eq!(words(&s).1, "3 files.");
    assert_eq!(words(&s).2, ["Show in folder"]);
    picture(&s, "beside");
    s.panel_action(PanelAction::Close);
    assert_eq!(title(&s), "Background work is done");
    assert_eq!(words(&s).1, "2 files done.");
    picture(&s, "background");
    s.panel_action(PanelAction::Close);
    assert!(!s.flow.panel_visible);

    let work = transcript(&dir.path().join("broken.m4a"));
    end(&s, work, Some("The file holds no sound"), None);
    until(&mut s, "told", |s| title(s) == "The transcript failed");
    assert_eq!(
        words(&s).1,
        "Your recording is safe. The file holds no sound."
    );
    picture(&s, "failed");
    // A capture takes the panel, and the notice comes back after it.
    s.flow.notice("Something else", String::new());
    s.news();
    assert_eq!(title(&s), "Something else");
    s.panel_action(PanelAction::Close);
    assert_eq!(title(&s), "The transcript failed");
}

#[test]
fn a_missing_model_is_said_at_once_and_old_jobs_are_not_told_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session(dir.path());
    end(&s, transcript(&dir.path().join("old.m4a")), None, None);
    s.use_ai();
    s.news();
    assert!(!s.flow.panel_visible);
    let wish = Transcript {
        ai: s.paths.ai(),
        model: SpeechModel::Parakeet,
        ..Transcript::default()
    };
    s.transcript_asked(&wish, &dir.path().join("new.m4a"));
    s.show_ai_notice();
    assert_eq!(title(&s), "The speech model has to be downloaded first");
    picture(&s, "model");
    let tasks = press(&mut s, "Open");
    assert!(matches!(tasks[..], [Task::OpenStudio(View::Work)]));
}

#[test]
fn a_watched_folder_is_looked_at_at_the_start_and_after_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("delivery notes");
    std::fs::create_dir(&inbox).unwrap();
    let mut s = session(dir.path());
    s.settings.ai.watched = vec![inbox.clone()];
    s.use_ai();
    let scans = |folder: &Path| {
        let all = SCANNED.lock().unwrap();
        all.iter().filter(|f| *f == folder).count()
    };
    until(&mut s, "looked at the start", |_| scans(&inbox) == 1);
    std::fs::write(inbox.join("note.pdf"), "x").unwrap();
    until(&mut s, "scanned", |_| scans(&inbox) == 2);

    // The list of the settings file changes.
    let other = dir.path().join("invoices");
    std::fs::create_dir(&other).unwrap();
    let mut settings = s.settings.clone();
    settings.ai.watched = vec![other.clone()];
    settings.save(&s.paths.settings_file()).unwrap();
    s.reload_settings();
    until(&mut s, "looked at the new one", |_| scans(&other) == 1);
}
