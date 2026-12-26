use super::*;
use crate::testing::{views, wants_shots, Stage, World};
use eframe::egui::{Key, Modifiers};
use spyglass_core::{audio::AudioNow, settings::Settings};
use spyglass_ui_model::commands::CommandId;
use std::sync::{Arc, Mutex};

/// A resident that does what it is asked, as far as a window can see.
fn steered(world: &mut World, start: Status) -> Arc<Mutex<Status>> {
    let status = Arc::new(Mutex::new(start));
    let (now, asked) = (status.clone(), world.asked.clone());
    let services = Arc::get_mut(&mut world.services).expect("not shared yet");
    services.resident = Arc::new(move |question| {
        let mut status = now.lock().unwrap();
        if *question != Question::Status {
            asked.lock().unwrap().push(question.clone());
        }
        let mut recording = status.audio.take();
        match question {
            Question::StartAudio => recording = Some(running()),
            Question::Run(CommandId::StopAudio) => recording = None,
            Question::Run(id) => {
                if let Some(audio) = &mut recording {
                    audio.paused = *id == CommandId::PauseAudio;
                }
            }
            _ => {}
        }
        status.audio = recording;
        Ok(status.clone())
    });
    status
}

fn running() -> AudioNow {
    AudioNow {
        started: true,
        ms: 75_400,
        sources: first_choice(),
        levels: vec![30, 5],
        ..AudioNow::default()
    }
}

fn file(world: &World) -> Settings {
    Settings::load(&world.services.paths.settings_file()).unwrap()
}

fn asked(world: &World, question: Question) -> bool {
    world.asked.lock().unwrap().contains(&question)
}

fn consented(world: &World) {
    world
        .services
        .settings
        .change(|s| s.audio.consent_read = true);
    world.services.settings.save().unwrap();
}

#[test]
fn the_note_comes_first_and_then_the_sources_are_saved_before_the_start() {
    let mut world = World::new();
    steered(&mut world, Status::default());
    let mut stage = world.open(AudioPage::default());
    stage.wait_for("Headset microphone");
    assert!(stage.has("Teams does not tell them that Spyglass records."));
    assert!(stage.has("Read the note at the top"));
    assert!(!stage.usable().contains(&"Start recording".into()));
    assert!(file(&world).audio.sources.is_empty(), "nothing chosen yet");

    stage.click("I understand");
    stage.until("saved", |_| file(&world).audio.consent_read);
    assert!(stage.has("Tell the people you record."));
    assert!(!stage.has("Before your first recording"));
    stage.click("Teams");
    stage.wait_for("Teams is already part of all sound of this computer");
    stage.click("Also keep each source in its own file");
    stage.until("saved", |_| file(&world).audio.separate_files);
    stage.click("Write a transcript afterwards");
    stage.until("saved", |_| file(&world).ai.transcribe_audio);
    assert!(!asked(&world, Question::StartAudio));
    stage.click("Start recording");
    stage.until("asked", |_| asked(&world, Question::StartAudio));
    let audio = file(&world).audio;
    assert_eq!(audio.sources.len(), 3);
    assert_eq!(audio.sources[..2], first_choice());

    stage.wait_for("Stop recording");
    assert!(stage.has("1:15"));
    assert!(stage.has("The recording goes on."));
    assert!(stage.has("No key yet"));
    assert_eq!(world.sounds.room().listening, 0, "the devices are free");
    stage.click("Pause");
    stage.wait_for("Resume");
    stage.click("Set a key");
    assert!(matches!(stage.wishes()[..], [Wish::Keys]));
    stage.click("Stop recording");
    stage.wait_for("The recording is saved");
    stage.click("Open the history");
    assert!(matches!(stage.wishes()[..], [Wish::Open(View::History)]));
}

#[test]
fn nothing_ticked_and_a_source_that_is_not_there() {
    let world = World::new();
    consented(&world);
    world.services.settings.change(|s| {
        s.audio.sources = vec![AudioSource::App {
            program: "later.exe".into(),
            name: "Later app".into(),
        }]
    });
    let mut stage = world.open(AudioPage::default());
    stage.until("why it is silent", |s| {
        s.explains("Not running now. Spyglass records it as soon as it starts.")
    });
    assert!(stage.has("Level of Later app"));
    stage.click("Later app");
    stage.wait_for("Tick at least one source to start.");
    assert!(!stage.usable().contains(&"Start recording".into()));
}

#[test]
fn the_meters_stop_when_the_window_goes() {
    let world = World::new();
    let mut stage = world.open(AudioPage::default());
    stage.wait_for("Level of My microphone");
    assert_eq!(world.sounds.room().listening, 1);
    let ctx = stage.h.ctx.clone();
    let page = &mut stage.h.state_mut().page;
    page.unseen();
    assert_eq!(world.sounds.room().listening, 0);
    assert_eq!(page.may_close(&ctx, &world.services), Leave::Yes);
}

#[test]
fn a_missing_recorder_a_missing_resident_and_an_earlier_problem_are_told() {
    let world = World::new();
    consented(&world);
    world.sounds.room().missing = true;
    let mut stage = world.open(AudioPage::default());
    stage.wait_for("The sound recorder (spyglass-recorder) is missing");
    assert!(stage.has("My microphone"));
    assert!(!stage.usable().contains(&"Start recording".into()));

    let world = World::without_resident();
    consented(&world);
    let mut stage = world.open(AudioPage {
        start: || anyhow::bail!("no"),
        ..AudioPage::default()
    });
    stage.wait_for("Spyglass is not running.");
    stage.click("Start Spyglass");
    stage.wait_for("Spyglass did not start.");

    let status = Status {
        audio_problem: Some("The microphone was taken away".into()),
        ..Status::default()
    };
    let world = World::with(status, |_| {});
    let mut stage = world.open(AudioPage::default());
    stage.wait_for("The microphone was taken away.");
}

#[test]
fn everything_is_reached_with_the_keyboard() {
    let world = World::new();
    consented(&world);
    let mut stage = world.open(AudioPage::default());
    stage.wait_for("Headset microphone");
    let names = stage.walk();
    for name in [
        "All sound of this computer",
        "My microphone",
        "Teams",
        "Also keep each source in its own file",
        "Write a transcript afterwards",
        "Start recording",
    ] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    stage.key(Modifiers::NONE, Key::Tab);
}

#[test]
fn pictures() {
    if !wants_shots() {
        return;
    }
    for (view, name) in views() {
        let mut world = World::new();
        let status = steered(&mut world, Status::default());
        let shot = |stage: &mut Stage, what: &str| {
            stage.settle();
            stage.shot(&format!("audio-{what}-{name}"));
        };
        let mut stage = world.open_as(AudioPage::default(), view);
        stage.wait_for("Headset microphone");
        shot(&mut stage, "note");
        consented(&world);
        shot(&mut stage, "choose");
        status.lock().unwrap().audio = Some(running());
        stage.wait_for("Stop recording");
        shot(&mut stage, "recording");
    }
}
