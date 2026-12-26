//! Names for the speakers of a transcript, in the window and on the disk.
use super::*;
use spyglass_core::ai::{voices::Print, NamedBy, Reading, Voice, VoiceStore};

fn voice(name: &str, direction: usize) -> Voice {
    let mut values = [0.0; 4];
    values[direction] = 1.0;
    Voice {
        name: name.into(),
        seconds: 12,
        named_by: NamedBy::Nobody,
        print: Print::new(&values),
    }
}

/// The conversation of `transcribed` between voices without a name.
pub(super) fn heard(world: &World, entry: &Entry) -> String {
    let id = transcribed(world, entry);
    let store = ResultStore::new(world.services.paths.ai());
    let change = |r: &mut Reading| {
        for line in &mut r.found.segments {
            line.speaker = match line.speaker.as_str() {
                "Skipper" => "Speaker 2".into(),
                _ => "Speaker 1".into(),
            };
        }
        r.voices = vec![voice("Speaker 1", 0), voice("Speaker 2", 1)];
    };
    store.change(&id, change).unwrap();
    id
}

fn result(world: &World, id: &str) -> Reading {
    let store = ResultStore::new(world.services.paths.ai());
    store.get(id).unwrap()
}

fn known(world: &World) -> Vec<String> {
    let people = VoiceStore::new(world.services.paths.ai()).read().unwrap();
    people.people.into_iter().map(|p| p.name).collect()
}

#[test]
fn a_speaker_gets_a_name_and_the_voice_is_remembered() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let id = heard(&world, &entry);
    let view = View {
        size: Some(egui::vec2(900.0, 1000.0)),
        ..View::default()
    };
    let (mut stage, speaker) = open(&world, entry, view);
    let chip = "Name Speaker 2, who speaks 0:08";
    stage.wait_for(chip);
    stage.click(chip);
    stage.wait_for("Who is Speaker 2?");
    stage.click("Listen to Speaker 2");
    assert_eq!(speaker.0.lock().unwrap().1.len(), 1);
    stage.type_in("Name of Speaker 2", "Robin");
    stage.shot("speaker-name");
    stage.click("Save name");
    stage.wait_for("Name Robin, who speaks 0:08");
    stage.until("the voice", |_| known(&world) == ["Robin"]);
    let now = result(&world, &id);
    assert_eq!(now.found.segments[1].speaker, "Robin");
    assert!(now.corrected.is_none(), "a name is no correction");
    assert_eq!(now.voices[1].named_by, NamedBy::User);

    // The other one is not remembered, and known names are offered.
    stage.click("Name Speaker 1, who speaks 0:08");
    stage.wait_for("Use the name Robin");
    stage.type_in("Name of Speaker 1", "Guest");
    stage.click("Remember this voice");
    stage.click("Save name");
    stage.wait_for("Name Guest, who speaks 0:08");
    stage.settle();
    assert_eq!(known(&world), ["Robin"]);

    // The same name makes them one speaker.
    stage.click("Name Guest, who speaks 0:08");
    stage.type_in("Name of Guest", "");
    stage.key(Modifiers::COMMAND, Key::A);
    stage.type_in("Name of Guest", "Robin");
    stage.wait_for("Both become Robin, as one speaker.");
    stage.click("Save name");
    stage.wait_for("Name Robin, who speaks 0:16");
    assert_eq!(result(&world, &id).voices.len(), 1);
}

#[test]
fn a_line_can_go_to_somebody_else() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let id = heard(&world, &entry);
    let (mut stage, _) = open(&world, entry, View::default());
    stage.wait_for("Correct text");
    stage.click("Correct text");
    stage.wait_for("Speaker at 0:03: Speaker 2");
    stage.shot("speaker-lines");
    stage.click("Speaker at 0:03: Speaker 2");
    stage.wait_for("Somebody else");
    stage.click("Somebody else");
    stage.wait_for("Name Speaker 3, who speaks 0:02");
    let now = result(&world, &id);
    assert_eq!(now.shown().segments[1].speaker, "Speaker 3");
    assert_eq!(now.found.segments[1].speaker, "Speaker 2");
}

#[test]
fn an_older_transcript_offers_to_tell_speakers_apart_and_a_number_can_be_given() {
    let world = World::new();
    let old = entry(&world, "Old call", 20);
    transcribed(&world, &old);
    let (mut stage, _) = open(&world, old, View::default());
    stage.wait_for("Tell speakers apart");
    drop(stage);
    let new = entry(&world, "New call", 20);
    heard(&world, &new);
    let (mut stage, _) = open(&world, new, View::default());
    stage.wait_for("Wrong number of speakers?");
    assert!(!stage.has("Tell speakers apart"));
    stage.click("Wrong number of speakers?");
    stage.shot("speaker-count");
    stage.click("Number of speakers: Find out");
    stage.wait_for("3");
    stage.click("3");
    stage.click("Transcribe again with this number of speakers");
    let queue = spyglass_core::ai::Queue::new(world.services.paths.ai());
    stage.until("the job", |_| {
        let jobs = queue.list(spyglass_core::ai::State::Waiting);
        jobs.iter().any(|j| j.work.speakers == Some(3))
    });
}
