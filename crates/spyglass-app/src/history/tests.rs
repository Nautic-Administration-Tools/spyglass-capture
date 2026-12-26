use super::*;
use crate::page::Leave;
use crate::testing::{hidden, planner, views, wants_shots, Stage, World, NOW};
use spyglass_core::{history::NewEntry, inbox::Inbox, registry::Shared};

fn filled() -> World {
    let world = World::new();
    for (i, title) in ["Tide table", "Harbour chart", "Crew list"]
        .iter()
        .enumerate()
    {
        let file = world.capture(title, &planner(i as u8 * 60));
        world.leave(&file, i as i64 * 20, title);
    }
    world
}

fn select(stage: &mut Stage, name: &str) {
    stage.wait_for(name);
    stage.until("the thumbnail", |_| true);
    stage
        .h
        .get_all_by_label_contains(name)
        .next()
        .unwrap()
        .click();
    stage.steps(4);
}

use egui_kittest::kittest::Queryable;

#[test]
fn captures_come_in_and_can_be_found_copied_and_pinned() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Tide table, Today 10:14, 1 of 3");
    assert!(stage.has("Harbour chart, Yesterday 14:14"));
    assert!(Inbox::new(world.services.paths.inbox())
        .waiting()
        .is_empty());

    stage.type_in("Search the history", "harb");
    stage.until("one result", |s| !s.has("Tide table"));
    select(&mut stage, "Harbour chart");
    stage.click("Copy");
    stage.wait_for("Copied. You can paste it now.");
    let copied = world.clipboard.image.lock().unwrap().take().unwrap();
    assert_eq!(copied, planner(60));
    stage.click("Add to favourites");
    stage.wait_for("favourite");
    stage.click("Show in folder");
    stage.until("the folder", |_| !world.shown().is_empty());
    stage.click("Edit");
    let wishes = stage.wishes();
    let [Wish::Open(View::Edit(file))] = &wishes[..] else {
        panic!("no editor");
    };
    assert!(file.ends_with("Harbour chart.png"));
    stage.click("Share");
    assert!(matches!(stage.wishes()[..], [Wish::Open(View::Share(_))]));

    // A capture that is taken while the window is open appears by itself.
    let file = world.capture("Harbour new", &planner(9));
    world.leave(&file, 0, "Harbour new");
    stage.wait_for("Harbour new");
}

#[test]
fn deleting_uses_the_recycle_bin_and_can_keep_the_file() {
    let world = filled();
    let file = |name: &str| world.folder.path().join("captures").join(name);
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.key(Modifiers::NONE, Key::Delete);
    stage.wait_for("Delete this capture?");
    assert!(stage.has("you can still get it back"));
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("it is gone", |s| !s.has("Tide table"));
    stage.wait_for("The capture is in the recycle bin.");
    let recycled = world.desktop.recycled.lock().unwrap().clone();
    assert_eq!(recycled, [file("Tide table.png")]);

    select(&mut stage, "Crew list");
    stage.click("Delete");
    stage.click("Cancel");
    assert!(stage.has("Crew list"));
    stage.click("Delete");
    stage.click("Remove from history only");
    stage.until("it is gone", |s| !s.has("Crew list"));
    assert!(file("Crew list.png").exists());
}

/// A slow drive must not make the first capture stay in the list as a missing file.
#[test]
fn another_action_does_not_make_a_deletion_forgotten() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.settle();
    let slow = world.desktop.recycled.lock().unwrap();
    stage.click("Delete");
    stage.click("Move to the recycle bin");
    select(&mut stage, "Crew list");
    stage.click("Copy");
    stage.wait_for("Copied.");
    drop(slow);
    stage.until("it is gone", |s| !s.has("Tide table"));
}

#[test]
fn closing_waits_until_a_deletion_is_noted() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.settle();
    let slow = world.desktop.recycled.lock().unwrap();
    stage.click("Delete");
    stage.click("Move to the recycle bin");
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let page = &mut stage.h.state_mut().page;
    assert_eq!(page.may_close(&ctx, &services), Leave::Wait);
    drop(slow);
    while page.may_close(&ctx, &services) != Leave::Yes {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let history = History::open(&world.services.paths.history_file()).unwrap();
    assert_eq!(history.page(&Query::default(), 0, 9).unwrap().total, 2);
}

/// A capture was taken while the studio was open, and shared from the panel.
#[test]
fn a_link_is_remembered_for_a_capture_that_is_not_in_the_list_yet() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    world.leave(&file, 0, "Berths");
    let shared = Shared {
        link: Some("https://img.example/1.png".into()),
        delete_link: None,
    };
    note_link(&world.services, &file, &shared).unwrap();
    let history = History::open(&world.services.paths.history_file()).unwrap();
    history
        .take_in(&Inbox::new(world.services.paths.inbox()))
        .unwrap();
    let entries = history.page(&Query::default(), 0, 9).unwrap().entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].link, shared.link);
}

#[test]
fn nothing_is_deleted_for_good_without_a_second_question() {
    let world = filled();
    let file = world.folder.path().join("captures").join("Tide table.png");
    let why = "This drive has no recycle bin.";
    *world.desktop.no_bin.lock().unwrap() = Some(why.into());
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    for sure in [false, true] {
        stage.click("Delete");
        stage.click("Move to the recycle bin");
        stage.wait_for("Delete this capture for good?");
        assert!(stage.has(why) && file.exists());
        if sure {
            stage.click("Delete for good");
        } else {
            stage.click("Cancel");
            assert!(stage.has("Tide table") && file.exists());
        }
    }
    stage.until("it is gone", |s| !s.has("Tide table"));
    stage.until("the file is gone", |_| !file.exists());
}

#[cfg(windows)]
#[test]
fn closing_waits_for_a_deletion_for_good_and_stays_when_it_fails() {
    use std::os::windows::fs::OpenOptionsExt;
    let world = filled();
    let file = world.folder.path().join("captures").join("Tide table.png");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    history
        .take_in(&Inbox::new(world.services.paths.inbox()))
        .unwrap();
    let entries = history.page(&Query::default(), 0, 9).unwrap().entries;
    let id = entries.iter().find(|e| e.path == file).unwrap().id;
    let (ctx, services) = (Context::default(), world.services.clone());
    let page = &mut HistoryPage::default();
    page.hear(&ctx, &services);
    let leave = |page: &mut HistoryPage| {
        page.ask(Order::Delete(
            id,
            spyglass_core::history::CaptureFile::Delete,
        ));
        loop {
            match page.may_close(&ctx, &services) {
                Leave::Wait => std::thread::sleep(std::time::Duration::from_millis(5)),
                answer => return answer,
            }
        }
    };
    // Another program has the file open and does not let it go.
    let mut open = std::fs::OpenOptions::new();
    let held = open.read(true).share_mode(1).open(&file).unwrap();
    assert_eq!(leave(page), Leave::No);
    assert!(page.trouble.take().is_some() && file.exists());
    drop(held);
    assert_eq!(leave(page), Leave::Yes);
    assert!(!file.exists());
}

#[test]
fn a_file_that_cannot_be_recycled_stays_in_the_history() {
    let world = filled();
    let file = world.folder.path().join("captures").join("Tide table.png");
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.settle();
    stage.click("Delete");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    stage.click("Move to the recycle bin");
    stage.wait_for("The capture is still in its place.");
    assert!(stage.has("Tide table"));
}

/// The list shows the capture with its edits, and the file in the folder is still the original.
#[test]
fn an_edited_capture_says_that_its_file_is_the_original() {
    let world = filled();
    let file = world.folder.path().join("captures").join("Tide table.png");
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.finish(&edit).unwrap();
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Tide table, Today 10:14, edited, 1 of 3");
    select(&mut stage, "Tide table");
    assert!(stage.has("Edited. The original file still shows everything"));
    assert!(stage.has("Show original file") && !stage.has("Show in folder"));
    select(&mut stage, "Harbour chart");
    assert!(stage.has("Show in folder") && !stage.has("Edited."));
}

#[test]
fn a_file_that_was_moved_can_be_shown_again() {
    let world = filled();
    let captures = world.folder.path().join("captures");
    let moved = captures.join("elsewhere.png");
    std::fs::rename(captures.join("Tide table.png"), &moved).unwrap();
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Tide table, Today 10:14, file not found");
    select(&mut stage, "Tide table");
    assert!(!stage.has("Copy"), "it would only fail");
    *world.desktop.file.lock().unwrap() = Some(moved);
    stage.click("Show where it is now");
    stage.until("it is back", |s| !s.has("file not found"));
    assert!(stage.has("Tide table"));
}

#[test]
fn the_keyboard_walks_through_the_grid() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.key(Modifiers::NONE, Key::ArrowRight);
    assert!(stage.has("Remove") || stage.has("Yesterday 14:14  ·"));
    stage.key(Modifiers::NONE, Key::End);
    stage.key(Modifiers::NONE, Key::Enter);
    let wishes = stage.wishes();
    let [Wish::Open(View::Edit(file))] = &wishes[..] else {
        panic!("no editor");
    };
    assert!(file.ends_with("Crew list.png"));
}

#[test]
fn a_damaged_history_is_kept_and_a_new_one_starts() {
    let world = World::with(Default::default(), |paths| {
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::write(paths.history_file(), "not a database, just text").unwrap();
    });
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("The history cannot be opened");
    stage.shot("history-damaged-light");
    stage.click("Keep the old file and start fresh");
    stage.wait_for("You have a new history");
    stage.wait_for("No captures yet");
    let backup = world.services.paths.data().join("history.unreadable.db");
    let old = std::fs::read_to_string(backup).unwrap();
    assert_eq!(old, "not a database, just text");
}

fn many(world: &World, count: i64) {
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let file = world.capture("shared picture", &planner(0));
    for i in 0..count {
        let entry = NewEntry {
            path: file.clone(),
            time_ms: NOW - i * 60_000,
            kind: Kind::Image,
            width: 800,
            height: 450,
            app: "Planner".into(),
            window_title: format!("Capture number {i}"),
        };
        history.add(&entry).unwrap();
    }
}

/// `SPYGLASS_MANY=10000` runs it with the number that we promise. Writing them takes a minute.
#[test]
fn many_captures_stay_fast_and_bounded() {
    let count = std::env::var("SPYGLASS_MANY").map_or(1_000, |n| n.parse().unwrap());
    let world = World::new();
    many(&world, count);
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for(" captures. Choose one");
    select(&mut stage, "Capture number 0,");
    let mut times = Vec::new();
    for _ in 0..60 {
        let start = std::time::Instant::now();
        stage.key(Modifiers::NONE, Key::PageDown);
        times.push(start.elapsed().as_secs_f64() * 1000.0 / 5.0);
    }
    stage.key(Modifiers::NONE, Key::End);
    stage.wait_for(&format!("Capture number {}", count - 1));
    times.sort_by(f64::total_cmp);
    println!(
        "a pass while paging: {:.1} ms median, {:.1} ms worst",
        times[30], times[59]
    );
    // A test build on a busy computer. Drawing all of them would take seconds.
    assert!(times[30] < 100.0);
    let tiles = stage
        .h
        .query_all_by_label_contains("Capture number")
        .count();
    assert!(tiles < 80, "{tiles} drawn");
}

#[test]
fn the_share_link_is_remembered() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    let file = world.folder.path().join("captures").join("Tide table.png");
    let shared = Shared {
        link: Some("https://img.example/1.png".into()),
        delete_link: None,
    };
    note_link(&world.services, &file, &shared).unwrap();
    stage.click("Copy link");
    stage.wait_for("The link is copied");
    let text = world.clipboard.text.lock().unwrap().clone();
    assert_eq!(text.as_deref(), Some("https://img.example/1.png"));
}

#[test]
fn pictures_of_the_history() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::new();
        let mut stage = world.open_as(HistoryPage::default(), view);
        stage.wait_for("No captures yet");
        stage.shot(&format!("history-empty-{end}"));
        let long = "A very long window title of a planner that tells everything about the harbour";
        let titles = [
            "Tide table",
            long,
            "Harbour chart",
            "港の計画 week 52",
            "Crew list",
            "Weather",
            "Old folder",
            "Map of the quay",
            "Lights",
            "Radio plan",
            "Costs 2027",
            "Visitors",
        ];
        for (i, title) in titles.iter().enumerate() {
            let file = world.capture(&format!("shot {i}"), &planner(i as u8 * 20));
            world.leave(&file, i as i64 * 9, title);
            if i == 1 {
                let mut edit = world.services.library.open(&file).unwrap();
                edit.document = hidden();
                world.services.library.finish(&edit).unwrap();
            }
            if i == 6 {
                std::fs::remove_file(file).unwrap();
            }
        }
        let mut stage = world.open_as(HistoryPage::default(), view);
        stage.wait_for("Tide table");
        stage.settle();
        stage.shot(&format!("history-{end}"));
        stage.click("Clean up...");
        stage.settle();
        stage.shot(&format!("history-clean-up-{end}"));
        stage.click("Cancel");
        select(&mut stage, "A very long");
        stage.click("Add to favourites");
        stage.settle();
        stage.shot(&format!("history-chosen-{end}"));
        stage.click("Delete");
        stage.shot(&format!("history-delete-{end}"));
        let why = "This drive has no recycle bin.";
        *world.desktop.no_bin.lock().unwrap() = Some(why.into());
        stage.click("Move to the recycle bin");
        stage.wait_for("Delete this capture for good?");
        stage.shot(&format!("history-no-bin-{end}"));
        stage.click("Cancel");
        stage.type_in("Search the history", "old");
        stage.until("found", |s| !s.has("Lights"));
        select(&mut stage, "Old folder");
        stage.settle();
        stage.shot(&format!("history-missing-{end}"));
        stage.type_in("Search the history", "zebra");
        stage.wait_for("Nothing found");
        stage.shot(&format!("history-nothing-{end}"));
    }
}

/// A sound recording with a file for each of two sources.
pub(super) fn recorded(world: &World) -> (std::path::PathBuf, std::path::PathBuf) {
    let folder = world.folder.path().join("captures");
    let sources = folder.join("Weekly call sources");
    std::fs::create_dir_all(&sources).unwrap();
    let file = folder.join("Weekly call.m4a");
    std::fs::write(&file, "sound").unwrap();
    for name in ["My microphone.m4a", "Teams.m4a"] {
        std::fs::write(sources.join(name), "sound").unwrap();
    }
    let entry = NewEntry {
        path: file.clone(),
        time_ms: NOW,
        kind: Kind::Audio,
        ..NewEntry::default()
    };
    Inbox::new(world.services.paths.inbox())
        .leave(&entry)
        .unwrap();
    (file, sources)
}

#[test]
fn a_sound_recording_is_played_copied_and_deleted_with_its_separate_files() {
    let world = filled();
    let (file, sources) = recorded(&world);
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Weekly call");
    assert!(stage.has("Audio recording"));
    assert!(stage.has("Separate files in \u{201c}Weekly call sources\u{201d}"));
    assert!(!stage.has("0 \u{d7} 0"));
    stage.click("Play");
    stage.until("the player", |_| {
        !world.desktop.opened.lock().unwrap().is_empty()
    });
    assert!(stage.wishes().is_empty(), "no editor for sound");
    stage.click("Copy file");
    stage.wait_for("The file is copied.");
    let copied = world.clipboard.text.lock().unwrap().clone();
    assert_eq!(copied, Some(file.display().to_string()));
    stage.click("Delete");
    stage.wait_for("Delete this recording?");
    assert!(stage.has("The separate files of each source stay"));
    stage.click("Move it and the separate files to the recycle bin");
    stage.until("all gone", |_| !sources.exists());
    assert!(!file.exists());
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 3);
}

#[test]
fn the_editor_plays_a_sound_recording_itself() {
    let world = filled();
    recorded(&world);
    let mut stage = world.open(crate::studio::page(spyglass_ui_model::studio::View::Editor));
    stage.until("the tile", |s| s.has("Recent audio recording: Weekly call"));
    stage
        .h
        .get_all_by_label_contains("Recent audio recording")
        .next()
        .unwrap()
        .click();
    stage.wait_for("Show in folder");
    assert!(stage.has("Audio recording") && !stage.has("Close"));
    // It plays in this window, so no other program opens.
    stage.wait_for("Play");
    assert!(world.desktop.opened.lock().unwrap().is_empty());
}

#[test]
fn the_history_groups_by_month_and_type() {
    let world = filled();
    let (file, _) = recorded(&world);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    // More than one part, so that the groups are whole before all of them are read.
    for i in 0..200 {
        let entry = NewEntry {
            path: file.clone(),
            time_ms: NOW - (40 + i) * 86_400_000,
            window_title: format!("Older {i}"),
            ..NewEntry::default()
        };
        history.add(&entry).unwrap();
    }
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Tide table");
    stage.click("Group by: No groups");
    stage.click("By month");
    stage.wait_for("December 2026");
    stage.wait_for("Tide table");
    select(&mut stage, "Tide table");
    stage.key(Modifiers::NONE, Key::End);
    stage.wait_for("Older 199");
    assert!(stage.has("May 2026") && !stage.has("December 2026"));

    stage.key(Modifiers::NONE, Key::Home);
    stage.click("Group by: By month");
    stage.click("By type");
    stage.wait_for("Pictures");
    select(&mut stage, "Tide table");
    stage.key(Modifiers::NONE, Key::End);
    // The only sound comes after all pictures, although it is the newest.
    stage.wait_for("Weekly call, ");
    stage.wait_for("Audio");
}

/// Pictures for people to look at.
#[test]
fn pictures_of_groups() {
    if !wants_shots() {
        return;
    }
    for (view, name) in views() {
        let world = filled();
        recorded(&world);
        let history = History::open(&world.services.paths.history_file()).unwrap();
        let file = world.capture("older", &planner(90));
        for i in 0..12 {
            let entry = NewEntry {
                path: file.clone(),
                time_ms: NOW - (30 + i * 5) * 86_400_000,
                window_title: format!("Berth plan {i}"),
                ..NewEntry::default()
            };
            history.add(&entry).unwrap();
        }
        for group in ["month", "type"] {
            let mut stage = world.open_as(HistoryPage::default(), view);
            stage.wait_for("Tide table");
            stage.click("Group by: No groups");
            stage.click(&format!("By {group}"));
            stage.settle();
            stage.shot(&format!("history-by-{group}-{name}"));
        }
    }
}

#[test]
fn pictures_of_sound_recordings() {
    if !wants_shots() {
        return;
    }
    for (view, name) in views().into_iter().take(2) {
        let world = filled();
        recorded(&world);
        let mut stage = world.open_as(HistoryPage::default(), view);
        select(&mut stage, "Weekly call");
        stage.settle();
        stage.shot(&format!("history-audio-{name}"));
        let mut stage = world.open_as(
            crate::studio::page(spyglass_ui_model::studio::View::Editor),
            view,
        );
        stage.until("the tile", |s| s.has("Recent audio recording: Weekly call"));
        stage.settle();
        stage
            .h
            .get_all_by_label_contains("Recent audio recording")
            .next()
            .unwrap()
            .click();
        stage.settle();
        stage.shot(&format!("editor-audio-{name}"));
    }
}

#[test]
fn several_chosen_captures_are_deleted_at_once() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    select(&mut stage, "Tide table");
    stage.key(Modifiers::SHIFT, Key::ArrowRight);
    stage.wait_for("2 captures chosen");
    stage.key(Modifiers::NONE, Key::Delete);
    stage.wait_for("Delete 2 captures?");
    // Enter alone deletes nothing.
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("closed", |s| !s.has("Delete 2 captures?"));
    assert!(world.desktop.recycled.lock().unwrap().is_empty());
    stage.key(Modifiers::NONE, Key::Delete);
    stage.wait_for("Delete 2 captures?");
    stage.click("Move the files to the recycle bin");
    stage.wait_for("2 removed from the history.");
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 2);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    assert_eq!(history.page(&Query::default(), 0, 9).unwrap().total, 1);
}

#[test]
fn old_captures_are_deleted_and_favourites_stay() {
    let world = World::new();
    let two_years = 24 * 731;
    for (title, hours) in [("Old chart", two_years), ("New chart", 1)] {
        let file = world.capture(title, &planner(0));
        world.leave(&file, hours, title);
    }
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Old chart");
    stage.click("Clean up...");
    stage.wait_for("1 capture. Favourites stay.");
    stage.click("Remove from history only");
    stage.until("gone", |s| !s.has("Old chart"));
    assert!(stage.has("New chart"));
    assert!(world.folder.path().join("captures/Old chart.png").exists());
}

mod sound;
