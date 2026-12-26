//! Deleting the audio files of recordings that have a transcript.
use super::*;
use spyglass_core::ai::{ResultStore, Segment, Want, Work};
use std::path::{Path, PathBuf};

fn captures(world: &World, name: &str) -> PathBuf {
    world.folder.path().join("captures").join(name)
}

fn transcribed(world: &World, file: &Path) {
    let store = ResultStore::new(world.services.paths.ai());
    let result = store.add(file).unwrap();
    let said = Segment {
        from_ms: 0,
        to_ms: 2_000,
        speaker: "Harbour office".into(),
        text: "Berth four is free until six.".into(),
    };
    store
        .change(&result.id, |r| r.found.segments = vec![said])
        .unwrap();
}

/// A recording of one source, `hours_ago` before now.
fn another(world: &World, name: &str, hours_ago: i64) -> PathBuf {
    let file = captures(world, &format!("{name}.m4a"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, vec![0; 2_000_000]).unwrap();
    let entry = NewEntry {
        path: file.clone(),
        time_ms: NOW - hours_ago * 3_600_000,
        kind: Kind::Audio,
        ..NewEntry::default()
    };
    Inbox::new(world.services.paths.inbox())
        .leave(&entry)
        .unwrap();
    file
}

fn kind_of(world: &World, file: &Path) -> Option<Kind> {
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let entries = history.page(&Query::default(), 0, 99).unwrap().entries;
    entries.iter().find(|e| e.path == file).map(|e| e.kind)
}

fn has_transcript(world: &World, file: &Path) -> bool {
    ResultStore::new(world.services.paths.ai())
        .of(file)
        .is_some()
}

/// The button of the question, not the one with the same name behind it.
fn answer(stage: &mut Stage, label: &str) {
    stage.steps(3);
    stage.h.get_all_by_label(label).last().unwrap().click();
    stage.steps(4);
}

const DONE: &str = "The audio file is in the recycle bin. The transcript is still here.";

#[test]
fn the_audio_file_goes_and_the_transcript_stays() {
    let world = filled();
    let (file, sources) = recorded(&world);
    transcribed(&world, &file);
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Weekly call, ");
    stage.click("Delete audio file");
    stage.wait_for("Delete the audio file?");
    assert!(stage.has("The transcript, the tags and the name stay."));
    assert!(stage.has("The separate files of each source go to the recycle bin too."));
    answer(&mut stage, "Delete audio file");
    stage.wait_for(DONE);
    assert!(!file.exists() && !sources.exists());
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 3);
    assert_eq!(kind_of(&world, &file), Some(Kind::Transcript));
    assert!(has_transcript(&world, &file));

    select(&mut stage, "Weekly call, ");
    stage.settle();
    assert!(stage.has(", transcript") && !stage.has("file not found"));
    stage.wait_for("Transcript, without the audio file");
    assert!(!stage.has("was moved"));
    for gone in ["Play", "Show in folder", "Copy file", "Delete audio file"] {
        assert!(!stage.usable().iter().any(|n| n == gone), "{gone}");
    }
    stage.h.event(egui::Event::Copy);
    stage.wait_for("There is no file to copy.");
    assert!(world.clipboard.text.lock().unwrap().is_none());
    stage.key(Modifiers::NONE, Key::Enter);
    assert!(matches!(
        stage.wishes()[..],
        [Wish::Open(View::Edit(ref f))] if *f == file
    ));

    // Cancel has the keyboard.
    stage.click("Delete");
    stage.wait_for("Delete this transcript?");
    assert!(stage.has("The transcript is deleted for good."));
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("closed", |s| !s.has("Delete this transcript?"));
    assert!(has_transcript(&world, &file));
    stage.click("Delete");
    stage.click("Delete transcript");
    stage.until("gone", |s| !s.has("Weekly call, "));
    assert_eq!(kind_of(&world, &file), None);
    assert!(!has_transcript(&world, &file));
}

#[test]
fn an_audio_file_that_cannot_go_stays_a_recording() {
    let world = filled();
    let file = another(&world, "Radio check", 0);
    transcribed(&world, &file);
    *world.desktop.no_bin.lock().unwrap() = Some("This drive has no recycle bin.".into());
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Radio check, ");
    stage.click("Delete audio file");
    answer(&mut stage, "Delete audio file");
    stage.wait_for("Delete the audio file for good?");
    assert_eq!(kind_of(&world, &file), Some(Kind::Audio));
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("closed", |s| !s.has("for good?"));
    assert!(file.exists());
    stage.click("Delete audio file");
    answer(&mut stage, "Delete audio file");
    stage.wait_for("Delete the audio file for good?");
    stage.click("Delete for good");
    stage.until("gone", |_| !file.exists());
    stage.until("marked", |_| {
        kind_of(&world, &file) == Some(Kind::Transcript)
    });
}

#[test]
fn a_recording_that_is_being_transcribed_or_has_no_lines_keeps_its_audio() {
    let world = filled();
    let busy = another(&world, "Radio check", 0);
    transcribed(&world, &busy);
    let silent = another(&world, "Engine noise", 1);
    let store = ResultStore::new(world.services.paths.ai());
    store.add(&silent).unwrap();
    let work = Work {
        file: busy.clone(),
        want: vec![Want::Transcript],
        ..Work::default()
    };
    crate::ai::queue(&world.services).add(work).unwrap();
    let mut stage = world.open(HistoryPage::default());
    for (name, why) in [
        ("Radio check, ", "Spyglass is still transcribing this file."),
        ("Engine noise, ", "There is no transcript to keep."),
    ] {
        select(&mut stage, name);
        stage.click("Delete audio file");
        answer(&mut stage, "Delete audio file");
        stage.wait_for(why);
        stage.click("Close this message");
    }
    assert!(busy.exists() && silent.exists());
    assert_eq!(kind_of(&world, &silent), Some(Kind::Audio));
}

#[test]
fn clean_up_deletes_the_audio_files_that_have_a_transcript() {
    let world = filled();
    let one = another(&world, "Radio check", 0);
    let two = another(&world, "Night watch", 1);
    let without = another(&world, "Engine noise", 2);
    transcribed(&world, &one);
    transcribed(&world, &two);
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Night watch");
    stage.click("Clean up...");
    // Nothing is old, so only Cancel is there. The button that comes next must not get its
    // keyboard.
    stage.wait_for("0 captures.");
    stage.click("Clean up: Audio with a transcript");
    stage.wait_for("2 audio files, 4.0 MB. Their transcripts stay.");
    stage.key(Modifiers::NONE, Key::Enter);
    stage.settle();
    assert!(one.exists() && two.exists());
    if stage.has("Delete audio files?") {
        stage.click("Cancel");
    }
    stage.click("Clean up...");
    stage.click("Clean up: Audio with a transcript");
    stage.wait_for("2 audio files, 4.0 MB.");
    stage.click("Delete the audio files");
    stage.wait_for("2 audio files are in the recycle bin. Their transcripts are still here.");
    assert!(!one.exists() && !two.exists() && without.exists());

    // The filter "Audio" has the recordings and what is left of them.
    stage.click("Kind: All kinds");
    stage.click("Audio");
    stage.until("no pictures", |s| !s.has("Tide table"));
    for name in ["Radio check", "Night watch", "Engine noise"] {
        stage.wait_for(name);
    }
    stage.click("Kind: Audio");
    stage.click("Transcripts");
    stage.until("only transcripts", |s| !s.has("Engine noise"));
    stage.wait_for("Radio check");
    stage.wait_for("Night watch");
}

#[test]
fn marked_recordings_can_lose_only_their_audio() {
    let world = World::new();
    let with = another(&world, "Radio check", 0);
    let without = another(&world, "Engine noise", 1);
    transcribed(&world, &with);
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Radio check, ");
    stage.key(Modifiers::SHIFT, Key::ArrowRight);
    stage.wait_for("2 captures chosen");
    stage.key(Modifiers::NONE, Key::Delete);
    stage.click("Delete only the audio files");
    stage.wait_for("1 audio file is in the recycle bin. Its transcript is still here.");
    assert!(stage.has("1 recording kept its audio file because it has no transcript."));
    assert!(!with.exists() && without.exists());

    // Deleting both now says that the transcript goes for good.
    stage.wait_for(", transcript");
    select(&mut stage, "Radio check, ");
    stage.key(Modifiers::SHIFT, Key::ArrowRight);
    stage.wait_for("2 captures chosen");
    stage.key(Modifiers::NONE, Key::Delete);
    stage.wait_for("Transcripts without audio are deleted for good.");
    stage.click("Move the files to the recycle bin");
    stage.wait_for("2 removed from the history.");
    assert!(!has_transcript(&world, &with));
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 2);
}

#[test]
fn the_strip_under_the_editor_deletes_the_audio_and_the_transcript() {
    let world = filled();
    let file = another(&world, "Radio check", 0);
    transcribed(&world, &file);
    let mut stage = world.open(crate::studio::page(spyglass_ui_model::studio::View::Editor));
    stage.until("the tile", |s| s.has("Recent audio recording: Radio check"));
    stage.settle();
    let menu = |stage: &mut Stage, what: &str| {
        stage
            .h
            .get_all_by_label_contains(what)
            .next()
            .unwrap()
            .click_secondary();
        stage.steps(4);
    };
    menu(&mut stage, "Recent audio recording: Radio check");
    stage.click("Delete audio file");
    stage.wait_for("Delete the audio file?");
    answer(&mut stage, "Delete audio file");
    stage.wait_for("Recent transcript: Radio check");
    assert!(!file.exists() && !stage.has("file not found"));

    menu(&mut stage, "Recent transcript: Radio check");
    stage.click("Delete");
    stage.wait_for("Delete this transcript?");
    stage.click("Cancel");
    assert!(stage.has("Recent transcript: Radio check"));
    menu(&mut stage, "Recent transcript: Radio check");
    stage.click("Delete");
    stage.click("Delete transcript");
    stage.until("gone", |s| !s.has("Recent transcript"));
}

/// In a low window a tile can be half under the bar, so it gets the keyboard and no click.
fn choose(stage: &mut Stage, searched: &mut bool) {
    stage.wait_for("Search the history");
    if !std::mem::replace(searched, true) {
        stage.type_in("Search the history", "radio");
        stage.until("found", |s| {
            s.has("Radio check, ") && !s.has("Tide table, ")
        });
    }
    stage.wait_for("Radio check, ");
    // Away and back, so that the tile gets the keyboard anew.
    stage.h.get_by_label("Search the history").focus();
    stage.steps(2);
    stage
        .h
        .get_all_by_label_contains("Radio check, ")
        .next()
        .unwrap()
        .focus();
    stage.steps(4);
}

#[test]
fn pictures_of_transcripts() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = filled();
        let (file, _) = recorded(&world);
        transcribed(&world, &file);
        let left = another(&world, "Radio check", 1);
        transcribed(&world, &left);
        for (name, hours_ago) in [("Night watch", 2), ("Pilot briefing", 3)] {
            transcribed(&world, &another(&world, name, hours_ago));
        }
        let mut stage = world.open_as(HistoryPage::default(), view);
        let mut searched = false;
        choose(&mut stage, &mut searched);
        stage.click("Delete audio file");
        stage.settle();
        stage.shot(&format!("sound-question-{end}"));
        answer(&mut stage, "Delete audio file");
        stage.wait_for(DONE);
        choose(&mut stage, &mut searched);
        stage.settle();
        stage.shot(&format!("sound-history-{end}"));
        stage.click("Delete");
        stage.settle();
        stage.shot(&format!("sound-delete-transcript-{end}"));
        stage.click("Cancel");
        stage.click("Clean up...");
        stage.click("Clean up: Audio with a transcript");
        stage.wait_for("3 audio files, ");
        stage.settle();
        stage.shot(&format!("sound-clean-up-{end}"));
        stage.click("Cancel");
        // The smallest window has no room for the strip.
        if end == "tiny" {
            continue;
        }
        let mut stage = world.open_as(
            crate::studio::page(spyglass_ui_model::studio::View::Editor),
            view,
        );
        stage.until("the tile", |s| s.has("Recent "));
        stage.settle();
        stage.shot(&format!("sound-strip-{end}"));
    }
    // The narrowest window with the whole row above the strip.
    let world = filled();
    let mut view = views()[0].0;
    view.size = Some(eframe::egui::vec2(600.0, 500.0));
    let mut stage = world.open_as(
        crate::studio::page(spyglass_ui_model::studio::View::Editor),
        view,
    );
    stage.wait_for("Tide table");
    stage.settle();
    stage.shot("sound-strip-narrow");
}
