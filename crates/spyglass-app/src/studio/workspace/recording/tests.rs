mod left;
mod speakers;

use super::*;
use crate::{
    page::{Page, Wish},
    studio::workspace::Workspace,
    testing::{Stage, View, World, NOW},
    theme::{self, color},
};
use eframe::egui::{self, pos2, Event, Key, Modifiers, PointerButton, Theme, Vec2};
use egui_kittest::kittest::Queryable;
use spyglass_core::{
    ai::{ResultStore, Segment, Want, Work},
    history::{History, NewEntry, Query},
    sound::Edit,
};
use spyglass_platform::sound::{Playing, SoundFile, SoundWriter, Speaker};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Says where it is, and makes no sound.
#[derive(Clone, Default)]
struct Silent(Arc<Mutex<(Playing, Vec<u64>)>>);

impl Speaker for Silent {
    fn play(&mut self, _: &Edit, from_ms: u64) {
        let mut all = self.0.lock().unwrap();
        all.0 = Playing {
            playing: true,
            position_ms: from_ms,
            problem: None,
        };
        all.1.push(from_ms);
    }
    fn pause(&mut self) {
        self.0.lock().unwrap().0.playing = false;
    }
    fn stop(&mut self) {
        self.pause();
    }
    fn now(&self) -> Playing {
        self.0.lock().unwrap().0.clone()
    }
}

/// The page of one recording, as the editor window shows it.
struct Shown {
    recording: Recording,
    history: HistoryPage,
}

impl Page for Shown {
    fn title(&self) -> String {
        "Recording".into()
    }
    fn size(&self) -> Vec2 {
        egui::vec2(1100.0, 640.0)
    }
    fn shows(&self, _: &spyglass_ui_model::studio::View) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        self.history.hear(ui.ctx(), services);
        // The frame of the editor window.
        let fill = color(theme::current(ui.ctx()).base);
        let frame = egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(12, 8));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.recording.show(ui, services, &mut self.history)
        });
        self.history.end();
        Vec::new()
    }
}

/// Bursts of a tone, so that the waveform looks like talking.
fn talking(path: &Path, seconds: u32) {
    let mut writer = SoundWriter::create(path).unwrap();
    for second in 0..seconds {
        let loud = [0.7, 0.45, 0.02, 0.6, 0.85, 0.3, 0.02][second as usize % 7];
        let samples: Vec<f32> = (0..48_000u32)
            .flat_map(|i| {
                let burst = (i as f32 / 48_000.0 * 9.4).sin().abs();
                let s = (i as f32 * 0.0576).sin() * loud * burst;
                [s, s]
            })
            .collect();
        writer.write(&samples).unwrap();
    }
    writer.finish().unwrap();
}

fn entry(world: &World, name: &str, seconds: u32) -> Entry {
    let folder = world.folder.path().join("captures");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{name}.wav"));
    talking(&path, seconds);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let new = NewEntry {
        path,
        time_ms: NOW - 3_600_000,
        kind: Kind::Audio,
        window_title: name.into(),
        ..NewEntry::default()
    };
    let id = history.add(&new).unwrap();
    history.get(id).unwrap().unwrap()
}

const SAID: [(&str, &str); 6] = [
    (
        "Harbour office",
        "Good morning, this is about the berth plan for Friday.",
    ),
    ("Skipper", "We arrive at about ten, with the tide."),
    (
        "Harbour office",
        "Berth four is free until six in the evening.",
    ),
    (
        "Skipper",
        "Then we take berth four. Can we have fresh water there?",
    ),
    (
        "Harbour office",
        "Yes, the tap at the north end works again since last week.",
    ),
    ("Skipper", "Good. See you on Friday."),
];

fn transcribed(world: &World, entry: &Entry) -> String {
    let store = ResultStore::new(world.services.paths.ai());
    let result = store.add(&entry.path).unwrap();
    let segments = SAID.iter().enumerate().map(|(i, (who, text))| Segment {
        from_ms: i as u64 * 3_000,
        to_ms: i as u64 * 3_000 + 2_800,
        speaker: (*who).into(),
        text: (*text).into(),
    });
    store
        .change(&result.id, |r| r.found.segments = segments.collect())
        .unwrap();
    result.id
}

fn open(world: &World, entry: Entry, view: View) -> (Stage, Silent) {
    let speaker = Silent::default();
    let mut recording = Recording::new(entry);
    let editor = recording.editor.as_mut().unwrap();
    editor.speaker = Box::new(speaker.clone());
    let page = Shown {
        recording,
        history: HistoryPage::default(),
    };
    let mut stage = world.open_as(page, view);
    stage.until("the waveform", |s| {
        s.has("Selection from") && !s.has("Reading the sound")
    });
    (stage, speaker)
}

/// The reading ends on another thread.
fn read_through(stage: &mut Stage) {
    for _ in 0..50 {
        stage.steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn type_time(stage: &mut Stage, field: &str, value: &str) {
    stage.until(field, |s| s.has(field));
    let node = stage.h.get_by_label(field);
    node.focus();
    stage.steps(2);
    stage.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    stage.h.get_by_label(field).type_text(value);
    stage.steps(2);
    stage.key(Modifiers::NONE, Key::Enter);
}

fn select(stage: &mut Stage, from: &str, to: &str) {
    type_time(stage, "Selection to", to);
    type_time(stage, "Selection from", from);
}

fn waveform(stage: &Stage) -> egui::Rect {
    stage.h.get_by_label("Waveform").rect()
}

fn spoken(stage: &Stage) -> String {
    use egui_kittest::kittest::NodeT;
    let node = stage.h.get_by_label("Waveform");
    node.accesskit_node().value().unwrap_or_default()
}

fn drag(stage: &mut Stage, from: f32, to: f32) {
    let area = waveform(stage);
    let at = |part: f32| pos2(area.left() + area.width() * part, area.center().y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    stage.h.event(Event::PointerMoved(at(from)));
    stage.steps(2);
    stage.h.event(button(at(from), true));
    stage.steps(2);
    stage.h.event(Event::PointerMoved(at((from + to) / 2.0)));
    stage.steps(2);
    stage.h.event(Event::PointerMoved(at(to)));
    stage.steps(2);
    stage.h.event(button(at(to), false));
    stage.steps(4);
}

#[test]
fn the_keyboard_selects_deletes_undoes_and_plays() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let (mut stage, speaker) = open(&world, entry, View::default());
    read_through(&mut stage);
    assert!(stage.has("0:00.0 / 0:20.0"), "{}", spoken(&stage));
    for _ in 0..5 {
        stage.key(Modifiers::SHIFT, Key::ArrowRight);
    }
    assert_eq!(spoken(&stage), "Selected 0:00.0 to 0:01.0 of 0:20.0");
    stage.key(Modifiers::NONE, Key::Delete);
    assert_eq!(spoken(&stage), "At 0:00.0 of 0:19.0");
    assert!(stage.has("Save as a new recording"));
    stage.key(Modifiers::COMMAND, Key::Z);
    assert_eq!(spoken(&stage), "At 0:00.0 of 0:20.0");
    assert!(!stage.has("Save as a new recording"));
    stage.key(Modifiers::COMMAND, Key::Y);
    assert_eq!(spoken(&stage), "At 0:00.0 of 0:19.0");

    stage.key(Modifiers::NONE, Key::End);
    stage.key(Modifiers::NONE, Key::Home);
    stage.key(Modifiers::NONE, Key::ArrowRight);
    stage.key(Modifiers::NONE, Key::Space);
    assert!(stage.has("Pause"));
    stage.key(Modifiers::NONE, Key::Space);
    assert_eq!(speaker.0.lock().unwrap().1, [190]);

    // Typed times, then cut and paste at the end.
    select(&mut stage, "2", "0:05");
    assert_eq!(spoken(&stage), "Selected 0:02.0 to 0:05.0 of 0:19.0");
    stage.key(Modifiers::COMMAND, Key::X);
    assert_eq!(spoken(&stage), "At 0:02.0 of 0:16.0");
    stage.key(Modifiers::NONE, Key::End);
    stage.key(Modifiers::COMMAND, Key::V);
    assert_eq!(spoken(&stage), "Selected 0:16.0 to 0:19.0 of 0:19.0");
}

#[test]
fn the_mouse_selects_moves_and_zooms() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let (mut stage, _) = open(&world, entry, View::default());
    read_through(&mut stage);
    drag(&mut stage, 0.25, 0.5);
    assert_eq!(spoken(&stage), "Selected 0:05.0 to 0:10.0 of 0:20.0");
    stage.click("Keep only this");
    assert_eq!(spoken(&stage), "At 0:00.0 of 0:05.0");
    stage.click("Undo");
    drag(&mut stage, 0.25, 0.5);
    // Taken in the middle and let go near the end.
    drag(&mut stage, 0.35, 0.9);
    assert_eq!(spoken(&stage), "Selected 0:13.0 to 0:18.0 of 0:20.0");

    stage
        .h
        .event(Event::PointerMoved(waveform(&stage).center()));
    stage.steps(2);
    assert!(!stage.has("Scroll the waveform"));
    stage.h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Unknown,
        delta: egui::vec2(0.0, 300.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    stage.steps(20);
    assert!(stage.has("Scroll the waveform"));
    stage.click("Zoom out");
    stage.click("Zoom out");
    stage.click("Zoom out");
    assert!(!stage.has("Scroll the waveform"));
}

#[test]
fn every_way_of_editing_is_under_more_and_saving_makes_a_new_recording() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let original = std::fs::read(&entry.path).unwrap();
    transcribed(&world, &entry);
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    read_through(&mut stage);
    stage.click("More ways to edit");
    select(&mut stage, "3", "6");
    for name in ["Silence", "Louder", "Softer", "Fade in", "Fade out", "Copy"] {
        stage.click(name);
    }
    stage.click("Delete");
    stage.click("Save as a new recording");
    stage.wait_for("The original is unchanged.");
    assert_eq!(std::fs::read(&entry.path).unwrap(), original);
    let saved = entry.path.with_file_name("Weekly call (edited).m4a");
    let length = SoundFile::open(&saved, 16_000, 1).unwrap().length_ms();
    assert!(length.abs_diff(17_000) < 200, "{length}");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let page = history.page(&Query::default(), 0, 9).unwrap();
    assert_eq!(page.total, 2);
    assert!(page
        .entries
        .iter()
        .any(|e| e.path == saved && e.kind == Kind::Audio));
    let result = ResultStore::new(world.services.paths.ai())
        .of(&saved)
        .unwrap();
    let lines = &result.shown().segments;
    assert_eq!((lines.len(), lines[1].from_ms), (5, 3_000));
    let left: Vec<_> = std::fs::read_dir(saved.parent().unwrap())
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn overwriting_cuts_the_recording_itself_with_its_transcript() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let before = std::fs::read(&entry.path).unwrap();
    let id = transcribed(&world, &entry);
    let sources = entry.path.with_file_name("Weekly call sources");
    std::fs::create_dir(&sources).unwrap();
    std::fs::write(sources.join("My microphone.m4a"), "sound").unwrap();
    *world.desktop.no_bin.lock().unwrap() = Some("This drive has no recycle bin.".into());
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    read_through(&mut stage);
    // A correction that is still being typed goes along.
    stage.click("Correct text");
    stage.until("the fields", |s| s.has("Text at 0:09"));
    stage.type_in("Text at 0:09", " Or milk.");
    select(&mut stage, "3", "6");
    stage.click("Delete");
    stage.click("Overwrite the recording");
    stage.wait_for("Saved over the recording.");
    let length = |file: &Path| SoundFile::open(file, 16_000, 1).unwrap().length_ms();
    let now = length(&entry.path);
    assert!(now.abs_diff(17_000) < 200, "{now}");
    let kept = entry
        .path
        .with_file_name("Weekly call (before editing).wav");
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    let moved = "Weekly call (before editing) sources";
    assert!(entry.path.with_file_name(moved).is_dir() && !sources.exists());
    let result = ResultStore::new(world.services.paths.ai())
        .get(&id)
        .unwrap();
    let lines = &result.shown().segments;
    assert_eq!((lines.len(), lines[1].from_ms), (5, 3_000));
    assert!(lines[2].text.contains("Or milk."), "{lines:?}");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let page = history.page(&Query::default(), 0, 9).unwrap();
    assert_eq!(page.total, 1);
    let bytes = std::fs::metadata(&entry.path).unwrap().len();
    assert_eq!(page.entries[0].bytes, bytes);
    // The page shows the shorter sound, without edits.
    stage.until("the new waveform", |s| s.has("Selection from"));
    read_through(&mut stage);
    assert!(!stage.has("Overwrite the recording"));
    assert!(spoken(&stage).contains("0:17."), "{}", spoken(&stage));
}

/// The format of Spyglass itself.
#[test]
fn an_m4a_file_is_overwritten_and_nothing_but_whole_sound_is_accepted() {
    let world = World::new();
    let mut entry = entry(&world, "Weekly call", 1);
    entry.path.set_extension("m4a");
    talking(&entry.path, 6);
    let length = || {
        let sound = SoundFile::open(&entry.path, 16_000, 1).unwrap();
        sound.length_ms()
    };
    let mut edit = Edit::new(length());
    edit.delete(1_000, 3_000);
    let save = |entry: &Entry, edit: &Edit| {
        let job = spyglass_core::job::JobContext::default();
        save::overwrite(&world.services, entry, edit, &job, &|| {})
    };
    save(&entry, &edit).unwrap().unwrap();
    assert!(length().abs_diff(4_000) < 200, "{}", length());
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 1);

    let before = std::fs::read(&entry.path).unwrap();
    edit.delete(0, edit.length());
    let problem = save(&entry, &edit).unwrap_err();
    assert!(problem.message.contains("Nothing is left"), "{problem}");
    let other = Entry {
        path: entry.path.with_extension("mp3"),
        ..entry.clone()
    };
    let problem = save(&other, &edit).unwrap_err();
    assert!(problem.message.contains("M4A and WAV"), "{problem}");
    assert_eq!(std::fs::read(&entry.path).unwrap(), before);
    let folder = std::fs::read_dir(entry.path.parent().unwrap()).unwrap();
    assert_eq!(folder.count(), 2, "nothing is left behind");
}

#[test]
fn a_recording_that_is_being_read_is_not_overwritten() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 5);
    let before = std::fs::read(&entry.path).unwrap();
    let work = Work {
        file: entry.path.clone(),
        want: vec![Want::Transcript],
        ..Work::default()
    };
    crate::ai::queue(&world.services).add(work).unwrap();
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    read_through(&mut stage);
    select(&mut stage, "1", "2");
    stage.click("Delete");
    stage.click("Overwrite the recording");
    stage.wait_for("Spyglass is still reading this file.");
    assert_eq!(std::fs::read(&entry.path).unwrap(), before);
    assert!(stage.has("Save as a new recording"), "the edit is there");
}

#[test]
fn a_line_plays_from_there_and_can_be_corrected_and_copied() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let id = transcribed(&world, &entry);
    let (mut stage, speaker) = open(&world, entry, View::default());
    stage.wait_for("Play from 0:06");
    let line = stage.h.query_all_by_label_contains("Play from 0:06").next();
    line.unwrap().click();
    stage.steps(4);
    assert_eq!(speaker.0.lock().unwrap().1, [6_000]);
    stage.click("Copy text");
    let copied = world.clipboard.text.lock().unwrap().clone().unwrap();
    assert!(
        copied.starts_with("Harbour office: Good morning"),
        "{copied}"
    );
    stage.click("Looks right");
    stage.wait_for("Checked");
    stage.click("Correct text");
    stage.until("the fields", |s| s.has("Text at 0:03"));
    stage.h.get_by_label("Text at 0:03").focus();
    stage.steps(2);
    stage
        .h
        .get_by_label("Text at 0:03")
        .type_text(" Or earlier.");
    stage.steps(2);
    stage.key(Modifiers::NONE, Key::Tab);
    let store = ResultStore::new(world.services.paths.ai());
    stage.until("saved", |_| store.get(&id).unwrap().corrected.is_some());
    let result = store.get(&id).unwrap();
    assert!(result.reviewed);
    assert!(result.shown().segments[1].text.contains("Or earlier."));
    assert!(!result.found.segments[1].text.contains("Or earlier."));

    let to = world.folder.path().join("call.srt");
    *world.desktop.new_file.lock().unwrap() = Some(to.clone());
    stage.click("Save transcript as");
    stage.wait_for("Saved as call.srt");
    let text = std::fs::read_to_string(to).unwrap();
    assert!(text.contains("00:00:06,000 --> 00:00:08,800"), "{text}");
}

#[test]
fn transcribing_asks_for_the_download_first_and_queues_the_work() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 3);
    let (mut stage, _) = open(&world, entry, View::default());
    stage.wait_for("Transcribe");
    stage.click("Options");
    assert!(stage.has("This model finds the language itself."));
    stage.click("Transcribe");
    stage.wait_for("Download and transcribe");
    stage.click("Not now");
    stage.until("nothing waits", |s| !s.has("Download needed"));
    stage.click("Transcribe");
    stage.wait_for("Download and transcribe");
    stage.click("Download and transcribe");
    stage.wait_for("Continue in the background");
    stage.click("Continue in the background");
    stage.wait_for("Waiting until the speech model is downloaded");
    assert!(stage.has("Cancel"));
}

#[test]
fn the_page_follows_a_recording_that_gets_a_name() {
    let world = World::new();
    let entry = entry(&world, "Recording 1", 3);
    let old = entry.path.clone();
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    stage.wait_for("Transcribe");
    // What `spyglass-ai` does at the end of its work.
    let queue = crate::ai::queue(&world.services);
    let work = Work {
        file: old.clone(),
        want: vec![Want::Transcript],
        rename: true,
        ..Work::default()
    };
    let job = queue.add(work).unwrap();
    let mut job = queue.claim(&job).unwrap().unwrap();
    let id = transcribed(&world, &entry);
    let new = old.with_file_name("2026-12-26 Berth plan.wav");
    std::fs::rename(&old, &new).unwrap();
    let store = ResultStore::new(world.services.paths.ai());
    let name = new.clone();
    store
        .change(&id, |r| {
            r.earlier_name = Some(std::mem::replace(&mut r.original, name));
        })
        .unwrap();
    job.done.result = Some(id);
    queue.finish(job).unwrap();
    stage.wait_for("The recording is now called 2026-12-26 Berth plan.wav");
    stage.until("the lines", |s| {
        s.h.query_by_label_contains("berth plan for Friday")
            .is_some()
    });
}

/// A recording that got its name from what was said in it.
fn named(world: &World) -> (Entry, PathBuf, String) {
    let entry = entry(world, "2026-12-26 Berth plan", 20);
    let earlier = entry.path.with_file_name("Recording 1.wav");
    let id = transcribed(world, &entry);
    ResultStore::new(world.services.paths.ai())
        .change(&id, |r| r.earlier_name = Some(earlier.clone()))
        .unwrap();
    (entry, earlier, id)
}

#[test]
fn a_new_name_can_be_undone_on_the_page_and_what_is_edited_stays() {
    let world = World::new();
    let (entry, earlier, id) = named(&world);
    let new = entry.path.clone();
    let (mut stage, _) = open(&world, entry.clone(), View::default());
    read_through(&mut stage);
    stage.wait_for("Undo name");
    if crate::testing::wants_shots() {
        for (view, tag) in crate::testing::views() {
            let (mut stage, _) = open(&world, entry.clone(), view);
            stage.wait_for("Undo name");
            stage.settle();
            stage.shot(&format!("sound-undo-name-{tag}"));
        }
    }
    select(&mut stage, "1", "2");
    stage.click("Delete");
    std::fs::write(&earlier, "another file").unwrap();
    stage.click("Undo name");
    stage.wait_for("Another file has the earlier name now");
    assert!(new.exists());

    std::fs::remove_file(&earlier).unwrap();
    stage.click("Undo name");
    stage.until("the earlier name", |s| {
        earlier.exists() && !s.has("Undo name")
    });
    assert!(!new.exists());
    stage.wait_for("We arrive at about ten");
    assert!(stage.has("Save as a new recording"), "the edit is there");
    let store = ResultStore::new(world.services.paths.ai());
    assert_eq!(store.get(&id).unwrap().earlier_name, None);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    stage.until("the history follows", |_| {
        let page = history.page(&Query::default(), 0, 9).unwrap();
        page.entries.iter().any(|e| e.path == earlier)
    });
}

#[test]
fn the_page_follows_a_name_that_was_undone_in_another_window() {
    let world = World::new();
    let (entry, earlier, id) = named(&world);
    let (mut stage, _) = open(&world, entry, View::default());
    stage.wait_for("Undo name");
    crate::history::undo_name(&world.services, &id).unwrap();
    stage.wait_for("The recording is now called Recording 1.wav");
    stage.wait_for("berth plan for Friday");
    assert!(earlier.exists() && !stage.has("Undo name"));
}

#[test]
fn a_line_that_is_still_typed_is_saved_when_the_page_goes_away() {
    let world = World::new();
    let entry = entry(&world, "Weekly call", 20);
    let id = transcribed(&world, &entry);
    let (mut stage, _) = open(&world, entry, View::default());
    stage.click("Correct text");
    stage.until("the fields", |s| s.has("Text at 0:03"));
    stage.type_in("Text at 0:03", " Or earlier.");
    drop(stage);
    let result = ResultStore::new(world.services.paths.ai()).get(&id);
    let result = result.unwrap();
    assert!(result.shown().segments[1].text.contains("Or earlier."));
}

#[test]
fn leaving_with_changes_asks_first() {
    let world = World::new();
    let first = entry(&world, "Weekly call", 5);
    let picture = world.capture("Tide table", &crate::testing::planner(0));
    world.leave(&picture, 0, "Tide table");
    let mut stage = world.open(Workspace::edit(picture));
    stage.wait_for("Recent audio recording: Weekly call");
    let tile = |stage: &mut Stage, what: &str| {
        let label = format!("Recent {what}");
        stage.wait_for(&label);
        stage.settle();
        stage
            .h
            .query_all_by_label_contains(&label)
            .next()
            .unwrap()
            .click();
        stage.steps(6);
    };
    tile(&mut stage, "audio recording: Weekly call");
    stage.wait_for("Selection from");
    read_through(&mut stage);
    select(&mut stage, "1", "2");
    stage.click("Delete");
    tile(&mut stage, "capture: Tide table");
    stage.wait_for("Keep your changes to this recording?");
    stage.click("Keep editing");
    assert!(stage.has("Selection from") && stage.has("0:04.0"));
    tile(&mut stage, "capture: Tide table");
    if crate::testing::wants_shots() {
        stage.shot("sound-question");
    }
    let before = std::fs::metadata(&first.path).unwrap().len();
    stage
        .h
        .query_all_by_label("Overwrite the recording")
        .last()
        .unwrap()
        .click();
    stage.wait_for("Copy the picture");
    assert!(std::fs::metadata(&first.path).unwrap().len() < before);
    tile(&mut stage, "audio recording: Weekly call");
    stage.wait_for("Selection from");
    read_through(&mut stage);
    select(&mut stage, "1", "2");
    stage.click("Delete");
    tile(&mut stage, "capture: Tide table");
    stage.click("Discard changes");
    stage.wait_for("Copy the picture");
    assert!(first.path.exists());
}

fn pictures(name: &str, world: &World, entry: &Entry, size: Option<Vec2>) {
    for (theme, shade) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let view = View {
            size,
            scale: 1.25,
            theme,
        };
        let (mut stage, _) = open(world, entry.clone(), view);
        read_through(&mut stage);
        stage.settle();
        read_through(&mut stage);
        stage.shot(&format!("sound-{name}-{shade}"));
        if name == "selection" {
            stage.click("More ways to edit");
            select(&mut stage, "4", "9.5");
            stage.click("Delete");
            select(&mut stage, "6", "8");
            stage.shot(&format!("sound-edited-{shade}"));
        }
    }
}

#[test]
fn a_recording_opens_in_the_editor_by_its_path() {
    let world = World::new();
    let path = entry(&world, "Weekly call", 5).path;
    let view = spyglass_ui_model::studio::View::Edit(path);
    let mut stage = world.open_as(crate::studio::page(view), View::default());
    stage.until("the waveform", |s| s.has("Selection from"));
    assert!(stage.has("Waveform"));
}

/// `SPYGLASS_SHOTS=<folder>` keeps the pictures.
#[test]
fn pictures_of_the_page() {
    if !crate::testing::wants_shots() {
        return;
    }
    let world = World::new();
    let short = entry(&world, "Weekly call", 20);
    pictures("empty", &world, &short, None);
    pictures("selection", &world, &short, None);
    pictures("narrow", &world, &short, Some(egui::vec2(560.0, 420.0)));
    let long = entry(&world, "Board meeting", 1_200);
    pictures("long", &world, &long, None);
    transcribed(&world, &short);
    pictures("transcript", &world, &short, None);
    speakers::heard(&world, &short);
    pictures("speakers", &world, &short, None);
    let path: PathBuf = short.path.clone();
    assert!(path.exists());
}
