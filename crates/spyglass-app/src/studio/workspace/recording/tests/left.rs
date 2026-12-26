//! Deleting the sound of a recording, and the page of the transcript that is left.
use super::*;
use spyglass_core::ai::{Queue, State};

const DELETE: &str = "Delete audio file";

/// Keeps only the transcript of this recording, as the history does.
fn left_of(world: &World, entry: &Entry) -> Entry {
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let store = ResultStore::new(world.services.paths.ai());
    assert!(history.keep_transcript(entry.id, &store).unwrap());
    std::fs::remove_file(&entry.path).unwrap();
    history.get(entry.id).unwrap().unwrap()
}

fn open_left(world: &World, entry: Entry, view: View) -> Stage {
    let page = Shown {
        recording: Recording::new(entry),
        history: HistoryPage::default(),
    };
    let mut stage = world.open_as(page, view);
    stage.wait_for("Copy text");
    stage
}

fn has_line(stage: &Stage, part: &str) -> bool {
    stage.h.query_all_by_label_contains(part).next().is_some()
}

#[test]
fn the_sound_can_only_go_when_the_transcript_is_finished() {
    let world = World::new();
    let bare = entry(&world, "Quiet call", 3);
    let (mut stage, _) = open(&world, bare, View::default());
    stage.wait_for("Transcribe");
    assert!(!stage.has(DELETE));
    drop(stage);

    let busy = entry(&world, "Busy call", 3);
    transcribed(&world, &busy);
    let work = Work {
        file: busy.path.clone(),
        want: vec![Want::Transcript],
        ..Work::default()
    };
    Queue::new(world.services.paths.ai()).add(work).unwrap();
    let (mut stage, _) = open(&world, busy, View::default());
    stage.wait_for("Cancel");
    assert!(stage.has("Copy text") && !stage.has(DELETE));
    drop(stage);
    assert_eq!(
        Queue::new(world.services.paths.ai())
            .list(State::Waiting)
            .len(),
        1
    );

    let done = entry(&world, "Weekly call", 5);
    transcribed(&world, &done);
    let (mut stage, _) = open(&world, done.clone(), View::default());
    stage.wait_for(DELETE);
    read_through(&mut stage);
    // Edits of the sound are not lost by this button.
    select(&mut stage, "1", "2");
    stage.click("Delete");
    stage.click(DELETE);
    stage.wait_for("Save or undo your changes to the sound first.");
    assert!(stage.has("Save as a new recording") && done.path.exists());
}

#[test]
fn what_is_left_has_the_lines_and_nothing_that_needs_the_sound() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let id = speakers::heard(&world, &entry);
    let left = left_of(&world, &entry);
    let mut stage = open_left(&world, left.clone(), View::default());
    stage.wait_for("The audio file was deleted.");
    assert!(has_line(&stage, "berth plan for Friday"));
    assert!(!has_line(&stage, "Play from"));
    for name in [
        "Play",
        "Transcribe",
        "Transcribe again",
        "Show in folder",
        "Copy file",
        "Undo name",
        "Wrong number of speakers?",
        "Tell speakers apart",
        DELETE,
    ] {
        assert!(!stage.has(name), "{name}");
    }

    stage.click("Name Speaker 2, who speaks 0:08");
    stage.type_in("Name of Speaker 2", "Robin");
    assert!(!stage.has("Listen to Speaker 2"));
    stage.click("Save name");
    stage.wait_for("Name Robin, who speaks 0:08");

    stage.click("Correct text");
    stage.until("the fields", |s| s.has("Text at 0:03"));
    stage.type_in("Text at 0:03", " Or earlier.");
    stage.key(Modifiers::NONE, Key::Tab);
    let store = ResultStore::new(world.services.paths.ai());
    stage.until("saved", |_| {
        let result = store.get(&id).unwrap();
        result.shown().segments[1].text.contains("Or earlier.")
    });

    if crate::testing::wants_shots() {
        drop(stage);
        for (size, tag) in [(None, ""), (Some(egui::vec2(560.0, 420.0)), "-narrow")] {
            for (theme, shade) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
                let view = View {
                    size,
                    scale: 1.25,
                    theme,
                };
                let mut stage = open_left(&world, left.clone(), view);
                stage.settle();
                stage.shot(&format!("sound-transcript-only{tag}-{shade}"));
            }
        }
    }
}

#[test]
fn a_recording_opens_as_what_is_there_now() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 5);
    transcribed(&world, &entry);
    let sound = std::fs::read(&entry.path).unwrap();
    let left = left_of(&world, &entry);
    let view = spyglass_ui_model::studio::View::Edit(left.path.clone());
    let mut stage = world.open_as(crate::studio::page(view.clone()), View::default());
    stage.wait_for("The audio file was deleted.");
    stage.wait_for("Copy text");
    drop(stage);

    // It came back from the recycle bin.
    std::fs::write(&left.path, sound).unwrap();
    let mut stage = world.open_as(crate::studio::page(view), View::default());
    stage.until("the waveform", |s| s.has("Selection from"));
    let history = History::open(&world.services.paths.history_file()).unwrap();
    assert_eq!(history.get(left.id).unwrap().unwrap().kind, Kind::Audio);
}

#[test]
fn the_page_follows_when_the_sound_is_deleted_somewhere_else() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 5);
    transcribed(&world, &entry);
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    stage.wait_for(DELETE);
    left_of(&world, &entry);
    stage.wait_for("The audio file was deleted.");
    stage.wait_for("Copy text");
    assert!(!stage.has(DELETE) && !stage.has("Show in folder"));
}

#[test]
fn a_new_recording_does_not_take_the_name_of_a_transcript_that_is_left() {
    let world = World::new();
    let original = entry(&world, "Weekly call", 6);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let path = original.path.with_file_name("Weekly call (edited).m4a");
    talking(&path, 3);
    let id = history
        .add(&NewEntry {
            path,
            time_ms: NOW,
            kind: Kind::Audio,
            ..NewEntry::default()
        })
        .unwrap();
    let earlier = history.get(id).unwrap().unwrap();
    let result = transcribed(&world, &earlier);
    let left = left_of(&world, &earlier);

    let mut edit = Edit::new(6_000);
    edit.delete(1_000, 2_000);
    let job = spyglass_core::job::JobContext::default();
    let saved = save::export(&world.services, &original, &edit, &job, &|| {});
    let (saved, _) = saved.unwrap().unwrap();
    assert!(saved.path.ends_with("Weekly call (edited) 2.m4a"));
    let store = ResultStore::new(world.services.paths.ai());
    assert_eq!(store.of(&left.path).unwrap().id, result);
    assert_eq!(store.get(&result).unwrap().shown().segments.len(), 6);
}

/// Presses the button, answers the question of the history and waits for what is left.
fn delete_in_the_editor(world: &World, entry: &Entry, height: f32) {
    let view = View {
        size: Some(egui::vec2(1100.0, height)),
        ..View::default()
    };
    let mut stage = world.open_as(Workspace::edit(entry.path.clone()), view);
    stage.wait_for(DELETE);
    stage.settle();
    stage.click(DELETE);
    stage.wait_for("Delete the audio file?");
    let buttons = stage.h.query_all_by_label(DELETE);
    buttons.last().unwrap().click();
    stage.wait_for("The audio file was deleted.");
    stage.wait_for("Copy text");
    assert!(!entry.path.exists() && !stage.has("Waveform"));
    assert!(!stage.has(DELETE) && !stage.has("Show in folder"));
}

#[test]
fn the_button_takes_the_sound_away_and_the_page_shows_what_is_left() {
    let world = World::new();
    // With the recent captures below the page, and in a window that has no room for them.
    for (name, height) in [("Weekly call", 760.0), ("Low window call", 320.0)] {
        let entry = entry(&world, name, 5);
        transcribed(&world, &entry);
        delete_in_the_editor(&world, &entry, height);
        let history = History::open(&world.services.paths.history_file()).unwrap();
        let now = history.get(entry.id).unwrap().unwrap();
        assert_eq!(now.kind, Kind::Transcript, "{name}");
    }
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 2);
}
