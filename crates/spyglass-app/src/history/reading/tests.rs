use crate::ai::samples::*;
use crate::history::HistoryPage;
use crate::testing::{Stage, World};
use eframe::egui::Modifiers;
use egui_kittest::kittest::Queryable;
use spyglass_core::ai::State;

fn filled() -> World {
    let world = World::new();
    let file = capture(&world, "Tide table");
    read(&world, &file, |r| {
        r.checks = vec!["One number is hard to read.".into()]
    });
    capture(&world, "Crew list");
    let paper = document(&world, "Delivery note.pdf");
    read(&world, &paper, |r| {
        r.found.tags = vec!["delivery".into()];
        r.found.category = "Invoice".into();
    });
    world
}

fn choose(stage: &mut Stage, name: &str, held: Modifiers) {
    stage.wait_for(name);
    stage.settle();
    let node = stage.h.query_all_by_label_contains(name).next().unwrap();
    node.click_modifiers(held);
    stage.steps(4);
}

#[test]
fn what_was_read_can_be_found_and_checked() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("To check (1)");
    stage.wait_for("Delivery note");
    choose(&mut stage, "Delivery note", Modifiers::NONE);
    stage.wait_for("Hide text and tags");
    stage.wait_for("Tags: delivery");
    pictures(&world, "history-document", HistoryPage::default, |s| {
        choose(s, "Delivery note", Modifiers::NONE);
        // In a narrow window the panel opens only when asked.
        if !s.has("Hide text and tags") {
            s.click("Text and tags");
        }
        s.wait_for("Looks right");
    });
    stage.click("To check (1)");
    stage.until("one", |s| !s.has("Crew list"));
    assert!(stage.has("Tide table"));
}

#[test]
fn several_captures_can_be_read_at_once() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    choose(&mut stage, "Tide table", Modifiers::NONE);
    choose(&mut stage, "Crew list", Modifiers::COMMAND);
    stage.wait_for("2 captures chosen");
    pictures(&world, "history-several", HistoryPage::default, |s| {
        s.wait_for("Tide table");
        // The smallest window shows only part of the list.
        choose(s, "Tide table", Modifiers::NONE);
        if s.has("Crew list") {
            choose(s, "Crew list", Modifiers::COMMAND);
        }
    });
    stage.click("Get the text");
    stage.until("two jobs", |_| {
        queue(&world).list(State::Waiting).len() == 2
    });
    stage.wait_for("2 files added to Background work.");
    stage.click("Choose none");
    stage.until("none", |s| !s.has("captures chosen"));
}

#[test]
fn a_new_name_can_be_undone_but_never_over_another_file() {
    let world = World::new();
    let file = capture(&world, "Harbour notice");
    let earlier = file.with_file_name("Screenshot.png");
    let id = read(&world, &file, |r| r.earlier_name = Some(earlier.clone()));
    std::fs::write(&earlier, b"another file").unwrap();
    let mut stage = world.open(HistoryPage::default());
    choose(&mut stage, "Harbour notice", Modifiers::NONE);
    stage.wait_for("Undo name");
    stage.click("Undo name");
    stage.wait_for("Another file has the earlier name now");
    assert_eq!(std::fs::read(&earlier).unwrap(), b"another file");
    assert!(file.exists());

    std::fs::remove_file(&earlier).unwrap();
    stage.click("Undo name");
    stage.wait_for("The earlier name is back.");
    assert!(earlier.exists() && !file.exists());
    assert_eq!(store(&world).get(&id).unwrap().earlier_name, None);
    let history = spyglass_core::history::History::open(&world.services.paths.history_file());
    let history = history.unwrap();
    stage.until("the history follows", |_| {
        let found = history.page(&Default::default(), 0, 10).unwrap().entries;
        found.iter().any(|e| e.path == earlier)
    });
}

/// Chooses in one of the lists above the captures.
fn filter(stage: &mut Stage, list: &str, choice: &str) {
    stage.until(list, |s| {
        s.h.query_all_by_label_contains(list).next().is_some()
    });
    stage.settle();
    let list = stage.h.query_all_by_label_contains(list).next();
    list.unwrap().click();
    stage.steps(4);
    stage.click(choice);
}

#[test]
fn the_filters_show_only_what_fits() {
    let world = filled();
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Delivery note");
    let only = |stage: &mut Stage, shown: &[&str]| {
        for name in ["Tide table", "Crew list", "Delivery note"] {
            // The whole list was read again, so each name comes or goes by itself.
            stage.until(name, |s| s.has(name) == shown.contains(&name));
        }
    };
    filter(&mut stage, "Tag: ", "delivery");
    only(&mut stage, &["Delivery note"]);
    filter(&mut stage, "Tag: ", "berth");
    only(&mut stage, &["Tide table"]);
    // Together they can find nothing, and one button shows all again.
    filter(&mut stage, "Category: ", "Invoice");
    stage.wait_for("Nothing found");
    stage.click("Show all captures");
    only(&mut stage, &["Tide table", "Crew list", "Delivery note"]);
    assert!(stage.has("Tag: All tags") && stage.has("Category: All categories"));

    filter(&mut stage, "Category: ", "Letter");
    only(&mut stage, &["Tide table"]);
    filter(&mut stage, "Category: ", "All categories");
    filter(&mut stage, "Kind: ", "Documents");
    only(&mut stage, &["Delivery note"]);
    filter(&mut stage, "Kind: ", "All kinds");
    stage.click("To check (1)");
    only(&mut stage, &["Tide table"]);
    // Checked now, so it leaves the list, and the filter can still be let go.
    let id = store(&world)
        .of(&world.folder.path().join("captures").join("Tide table.png"))
        .unwrap()
        .id;
    store(&world).change(&id, |r| r.reviewed = true).unwrap();
    stage.wait_for("Nothing found");
    stage.click("To check (0)");
    only(&mut stage, &["Tide table", "Crew list", "Delivery note"]);
}
