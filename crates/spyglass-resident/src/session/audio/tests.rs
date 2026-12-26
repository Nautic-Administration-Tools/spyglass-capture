//! Audio recording beside the capture flow, with small scripts in the place of the recorder.
//! Nothing is listened to and nothing of the screen is read.
use super::*;
use crate::recorder::Patience;
use spyglass_core::{audio::AudioSource, paths::Paths, paths::Places};
use spyglass_ui_model::{
    backend::Wake,
    fakes,
    flow::{panel_state::Content, Phase},
    selection::{Choice, Mode, Source},
    studio::Question,
};
use std::{path::Path, sync::Arc};

/// Runs for ever without a word.
const SILENT: &str = ":a\r\nping -n 2 127.0.0.1 >nul\r\ngoto a";

/// Records until the test makes the file `end` beside the script, and then saves.
const UNTIL_END: &str = concat!(
    "echo {\"started\":{\"notice\":\"Teams is not running yet\"}}\r\n",
    "echo {\"time\":{\"ms\":61000}}\r\n",
    ":a\r\n",
    "if exist \"%~dp0end\" goto b\r\n",
    "ping -n 2 127.0.0.1 >nul\r\n",
    "goto a\r\n",
    ":b\r\n",
    "echo {\"savedaudio\":{\"path\":\"a.m4a\",\"ms\":62000,\"separate\":[]}}"
);

fn chosen(folder: &Path) -> Settings {
    let mut settings = Settings {
        capture_folder: Some(folder.join("captures")),
        // Straight to the countdown.
        video_ask_first: false,
        ..Settings::default()
    };
    settings.audio.sources = vec![AudioSource::DefaultMicrophone];
    settings.audio.consent_read = true;
    settings
}

fn session(folder: &Path, script: &str, settings: &Settings) -> Session {
    let places = Places {
        forced_data: Some(folder.join("data")),
        ..Places::default()
    };
    let paths = Paths::choose(&places).unwrap();
    settings.save(&paths.settings_file()).unwrap();
    let wake: Wake = Arc::new(|| {});
    let mut session = Session::new(paths, &fakes::services(), wake);
    let program = folder.join("recorder.cmd");
    std::fs::write(&program, format!("@echo off\r\n{script}\r\n")).unwrap();
    session.use_recorder(Some(program));
    session.set_patience(Patience {
        start: Duration::from_secs(20),
        between: Duration::from_secs(20),
        finishing: Duration::from_secs(8),
    });
    session
}

fn until(s: &mut Session, what: &str, done: impl Fn(&Session) -> bool) -> Vec<Task> {
    let end = Instant::now() + Duration::from_secs(30);
    let mut tasks = Vec::new();
    while !done(s) {
        assert!(Instant::now() < end, "{what}");
        tasks.extend(s.news());
        std::thread::sleep(Duration::from_millis(10));
    }
    tasks
}

fn title(s: &Session) -> String {
    s.flow
        .panel
        .as_ref()
        .map_or_else(String::new, |p| p.status().1)
}

fn is_studio(tasks: &[Task]) -> bool {
    matches!(tasks, [Task::OpenStudio(View::Audio)])
}

#[test]
fn starting_at_once_needs_a_choice_from_before() {
    let folder = tempfile::tempdir().unwrap();
    let mut settings = chosen(folder.path());
    settings.audio.consent_read = false;
    let mut s = session(folder.path(), SILENT, &settings);
    assert!(is_studio(&s.run(CommandId::ToggleAudio)));
    settings.audio.consent_read = true;
    settings.audio.sources.clear();
    settings.save(&s.paths.settings_file()).unwrap();
    assert!(is_studio(&s.run(CommandId::ToggleAudio)));
    let (status, _) = s.answer(Question::StartAudio);
    assert!(status.audio.is_none() && status.audio_problem.is_some());
    assert!(is_studio(&s.run(CommandId::RecordAudio)));
    assert!(
        s.run(CommandId::StopRecording).is_empty(),
        "nothing to stop"
    );
}

#[test]
fn audio_runs_beside_captures_and_ends_in_the_panel() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), UNTIL_END, &chosen(folder.path()));
    let (status, _) = s.answer(Question::StartAudio);
    assert!(status.audio.is_some() && status.available.audio_now);
    assert!(!status.available.recording_now);
    until(&mut s, "no time", |s| {
        s.audio().is_some_and(|a| a.now.ms == 61_000)
    });
    assert!(s.audio().unwrap().now.notice.is_some());
    // The capture key takes a picture and leaves the recording alone.
    s.run(CommandId::CaptureAllScreens);
    until(&mut s, "no capture", |s| !s.runner.is_busy());
    assert!(!s.audio().unwrap().now.stopping);
    s.run(CommandId::PauseAudio);
    assert!(s.audio().unwrap().now.paused);
    s.run(CommandId::ResumeAudio);
    assert!(!s.audio().unwrap().now.paused);
    s.handle(Event::Interrupted);
    assert!(!s.audio().unwrap().now.stopping, "a lock is no reason");

    s.run(CommandId::ToggleAudio);
    assert!(s.audio().unwrap().now.stopping);
    std::fs::write(folder.path().join("end"), "").unwrap();
    until(&mut s, "not saved", |s| s.audio().is_none());
    assert_eq!(title(&s), "Audio saved");
    let panel = s.flow.panel.as_ref().unwrap();
    assert!(matches!(&panel.content, Content::Audio(a) if a.ms == 62_000 && !a.early));
    let first = panel.actions(s.available)[0].id;
    assert_eq!(
        first,
        CommandId::Edit,
        "the editor is the main way to see it"
    );
    assert!(s.watch_audio(Instant::now()).1.is_none());
}

#[test]
fn the_stop_key_takes_the_video_first_and_the_audio_next() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), SILENT, &chosen(folder.path()));
    s.answer(Question::StartAudio);
    s.run(CommandId::CaptureVideo);
    until(&mut s, "no overlay", |s| {
        matches!(s.flow.phase, Phase::Choosing(_))
    });
    s.handle(Event::Chosen(Choice {
        window: None,
        area: spyglass_core::Rect::new(10, 10, 200, 100),
        source: Source::Region,
        mode: Mode::Video,
    }));
    s.handle(Event::CountedDown);
    s.run(CommandId::CaptureRegion);
    assert!(s.flow.recording().unwrap().stopping);
    assert!(!s.audio().unwrap().now.stopping);
    s.run(CommandId::StopRecording);
    assert!(!s.audio().unwrap().now.stopping, "the video still ends");
    until(&mut s, "the video does not end", |s| s.flow.is_idle());
    s.run(CommandId::StopRecording);
    assert!(s.audio().unwrap().now.stopping);
}

#[test]
fn a_recorder_that_crashes_is_reported() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), "exit /b 3", &chosen(folder.path()));
    s.answer(Question::StartAudio);
    until(&mut s, "still there", |s| s.audio().is_none());
    assert_eq!(title(&s), "The audio recording stopped unexpectedly");
    assert!(s.answer(Question::Status).0.audio_problem.is_some());
    s.use_recorder(Some(folder.path().join("gone.exe")));
    let (status, _) = s.answer(Question::StartAudio);
    assert!(status.audio.is_none());
    assert_eq!(title(&s), "The audio could not be recorded");
}

#[test]
fn quit_stops_and_saves_the_audio_first() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), UNTIL_END, &chosen(folder.path()));
    s.answer(Question::StartAudio);
    assert!(s.run(CommandId::Quit).is_empty(), "first the audio");
    assert!(s.audio().unwrap().now.stopping);
    std::fs::write(folder.path().join("end"), "").unwrap();
    let tasks = until(&mut s, "not saved", |s| s.audio().is_none());
    assert!(matches!(tasks[..], [Task::Quit]), "{tasks:?}");
}

#[test]
fn the_job_takes_the_name_of_the_one_app() {
    let folder = tempfile::tempdir().unwrap();
    let mut settings = chosen(folder.path());
    let s = session(folder.path(), SILENT, &settings);
    let job = s.store.audio_job(SystemTime::now());
    assert!(job.stem.ends_with("Audio"), "{}", job.stem);
    assert!(job.temporary.to_string_lossy().ends_with(".m4a"));
    settings.audio.sources.push(AudioSource::App {
        program: "ms-teams.exe".into(),
        name: "Teams".into(),
    });
    s.store.set_settings(settings);
    assert!(s.store.audio_job(SystemTime::now()).stem.ends_with("Teams"));
}
