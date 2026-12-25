//! The resident around a recording, with small scripts in the place of the recorder. Nothing of
//! the screen is read.
use super::*;
use crate::recorder::Patience;
use spyglass_core::{inbox::Inbox, paths::Paths, paths::Places, settings::Settings, Rect};
use spyglass_ui_model::{
    backend::Wake,
    commands::CommandId,
    fakes,
    flow::{panel_state::Content, Phase},
    selection::{Choice, Mode, Source},
};
use std::{path::Path, sync::Arc};

fn session(folder: &Path, script: &str) -> Session {
    let places = Places {
        forced_data: Some(folder.join("data")),
        ..Places::default()
    };
    let paths = Paths::choose(&places).unwrap();
    let settings = Settings {
        capture_folder: Some(folder.join("videos")),
        ..Settings::default()
    };
    settings.save(&paths.settings_file()).unwrap();
    let wake: Wake = Arc::new(|| {});
    let mut session = Session::new(paths, &fakes::services(), wake);
    let program = folder.join("recorder.cmd");
    std::fs::write(&program, format!("@echo off\r\n{script}\r\n")).unwrap();
    session.use_recorder(Some(program));
    session.set_patience(Patience {
        start: Duration::from_secs(8),
        between: Duration::from_secs(8),
        finishing: Duration::from_secs(1),
    });
    session
}

/// Runs for ever without a word, as a recorder that hangs.
const SILENT: &str = ":a\r\nping -n 2 127.0.0.1 >nul\r\ngoto a";

fn record(s: &mut Session) -> Vec<Task> {
    count_down(s);
    s.handle(Event::CountedDown)
}

/// Up to the countdown.
fn count_down(s: &mut Session) -> Vec<Task> {
    s.run(CommandId::CaptureVideo);
    let end = Instant::now() + Duration::from_secs(10);
    while !matches!(s.flow.phase, Phase::Choosing(_)) {
        assert!(Instant::now() < end, "no overlay");
        s.news();
        std::thread::sleep(Duration::from_millis(5));
    }
    s.handle(Event::Chosen(Choice {
        window: None,
        area: Rect::new(10, 10, 200, 100),
        source: Source::Region,
        mode: Mode::Video,
    }))
}

/// Waits until the recording is over, and returns what the windows were asked to do.
fn until_idle(s: &mut Session) -> Vec<Task> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut tasks = Vec::new();
    while !s.flow.is_idle() {
        assert!(Instant::now() < end, "still recording");
        tasks.extend(s.watch_recording(Instant::now()).0);
        std::thread::sleep(Duration::from_millis(10));
    }
    tasks
}

fn title(s: &Session) -> String {
    s.flow.panel.as_ref().unwrap().status().1
}

#[test]
fn a_recorder_that_crashes_is_reported_and_the_resident_is_ready_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), "exit /b 3");
    record(&mut s);
    until_idle(&mut s);
    assert_eq!(title(&s), "The recording stopped unexpectedly");
    assert!(!s.available.recording_now && s.flow.panel_visible);
    assert!(s.watch_recording(Instant::now()).1.is_none());
}

#[test]
fn a_recorder_that_never_answers_is_ended() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), SILENT);
    record(&mut s);
    assert!(s.available.recording_now && s.available.record_video);
    assert!(s.watch_recording(Instant::now()).1.is_some());
    assert!(s.run(CommandId::CaptureRegion).is_empty(), "the key stops");
    assert!(s.flow.recording().unwrap().stopping);
    until_idle(&mut s);
    assert_eq!(title(&s), "The recording stopped unexpectedly");
}

#[test]
fn a_finished_video_comes_to_the_panel() {
    let folder = tempfile::tempdir().unwrap();
    let say = concat!(
        r#"echo {"started":{"notice":null}}"#,
        "\r\n",
        r#"echo {"saved":{"path":"a.mp4","width":200,"height":100,"ms":2000}}"#
    );
    let mut s = session(folder.path(), say);
    record(&mut s);
    until_idle(&mut s);
    assert_eq!(title(&s), "Video saved");
    assert!(matches!(
        &s.flow.panel.as_ref().unwrap().content,
        Content::Video(v) if v.ms == 2000
    ));
}

#[test]
fn quit_waits_for_the_video_and_a_missing_program_is_said() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), SILENT);
    record(&mut s);
    assert!(s.run(CommandId::Quit).is_empty(), "first the video");
    let tasks = until_idle(&mut s);
    assert!(matches!(tasks[..], [Task::Quit]), "{tasks:?}");

    s.use_recorder(Some(folder.path().join("gone.exe")));
    record(&mut s);
    assert!(s.flow.is_idle());
    assert_eq!(title(&s), "The video could not be recorded");
    assert!(Inbox::new(s.paths.inbox()).waiting().is_empty());
}

/// Keeps what it is told in `heard` beside the script, until its input ends.
const LISTENS: &str = "findstr \"^\" >\"%~dp0heard\"";

fn heard(folder: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(folder.join("heard")).unwrap_or_default();
        if text.contains("discard") || text.contains("\"go\"") || Instant::now() > end {
            return text;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_recorder_starts_with_the_countdown_and_hears_go_or_discard() {
    for (event, word) in [
        (Event::CountedDown, "\"go\""),
        (Event::Cancelled, "\"discard\""),
        (Event::Interrupted, "\"discard\""),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let mut s = session(folder.path(), LISTENS);
        count_down(&mut s);
        assert!(s.recorder.is_some() && !s.available.recording_now);
        s.handle(event);
        let going = s.flow.recording().is_some();
        assert_eq!(going, word == "\"go\"");
        assert_eq!(s.recorder.is_some(), going);
        // A script ends its input only when the recorder is dropped.
        s.recorder = None;
        let text = heard(folder.path());
        assert!(
            text.contains("\"wait\":true") && text.contains(word),
            "{text}"
        );
    }
}

#[test]
fn a_recorder_that_fails_during_the_countdown_ends_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), "exit /b 3");
    count_down(&mut s);
    until_idle(&mut s);
    assert_eq!(title(&s), "The video could not be recorded");
    assert!(s.recorder.is_none() && s.flow.panel_visible);
}
