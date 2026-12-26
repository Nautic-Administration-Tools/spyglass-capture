//! The windows of reading, describing and transcribing, with only the keyboard.
use super::{check, focused, place, NONE, TINY};
use crate::{
    ai::{
        download::Requester,
        rules::RulesPage,
        samples::{alone, capture, job, queue, read, store, Alone},
        text::TextPanel,
        work::WorkPage,
    },
    history::HistoryPage,
    settings::SettingsPage,
    testing::{Stage, View as Look, World},
};
use eframe::egui::{Key, Modifiers, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use spyglass_core::ai::{result::Field, rules, Reading, State, Want};

/// Goes on with Tab until this has the keyboard.
fn tab_to(stage: &mut Stage, name: &str) {
    for _ in 0..200 {
        if focused(stage).starts_with(name) {
            return;
        }
        stage.key(NONE, Key::Tab);
    }
    panic!("Tab never comes to {name}");
}

fn press(stage: &mut Stage, name: &str, key: Key) {
    tab_to(stage, name);
    stage.key(NONE, key);
}

/// Where the control with the keyboard is, and that its ring can be seen.
fn focus_is_visible(stage: &mut Stage, window: Rect) {
    let all = stage.h.root().children_recursive();
    let node = all.into_iter().find(|n| n.is_focused()).expect("a focus");
    let name = node.accesskit_node().label();
    let shown = node.rect().intersect(window);
    assert!(
        shown.is_positive() && shown.height() >= node.rect().height().min(12.0),
        "{name:?} at {:?}",
        node.rect()
    );
}

fn with_values(result: &mut Reading) {
    let field = |name: &str, value| Field {
        name: name.into(),
        value,
    };
    result.checks = vec!["One number is hard to read.".into()];
    result.found.fields = vec![
        field("ship", "Aurora".into()),
        field("paid", true.into()),
        field(
            "lines",
            serde_json::json!([{ "what": "rope", "count": "2" }]),
        ),
    ];
}

#[test]
fn text_and_tags_are_corrected_without_a_mouse() {
    for look in [Look::default(), TINY] {
        let world = World::new();
        let file = capture(&world, "Tide table");
        let id = read(&world, &file, with_values);
        let mut panel = TextPanel::new(file);
        let page = alone((340.0, 900.0), move |ui, services| panel.show(ui, services));
        let size = look.size.unwrap_or(eframe::egui::vec2(340.0, 900.0));
        let mut stage = world.open_as(page, look);
        stage.wait_for("Looks right");
        stage.settle();
        let names = check(&mut stage);
        let order = [
            "Looks right",
            "Title",
            "Choose a category",
            "Remove the tag harbour",
            "Add a tag",
            "Value: ship",
            "Value: paid: Yes",
            "Value: lines, row 1, count",
            "Value: lines, remove row 1",
            "Value: lines, add a row",
            "Text",
            "Copy text",
        ];
        let places: Vec<_> = order.iter().map(|n| place(&names, n)).collect();
        assert!(places.is_sorted(), "{names:?}");
        let window = Rect::from_min_size(Default::default(), size);
        for _ in &names {
            stage.key(NONE, Key::Tab);
            focus_is_visible(&mut stage, window);
        }

        // The list of categories: open, let go with Escape, open again and choose.
        press(&mut stage, "Choose a category", Key::Enter);
        stage.wait_for("Invoice");
        stage.key(NONE, Key::Escape);
        assert!(!stage.has("Invoice"), "Escape closes the list");
        press(&mut stage, "Choose a category", Key::Space);
        press(&mut stage, "Invoice", Key::Enter);
        press(&mut stage, "Remove the tag harbour", Key::Space);
        press(&mut stage, "Value: paid: No", Key::Space);
        press(&mut stage, "Value: lines, remove row 1", Key::Enter);
        stage.until("saved", |_| {
            let shown = store(&world).get(&id).unwrap().corrected;
            shown.is_some_and(|c| {
                c.category == "Invoice"
                    && c.tags == ["berth"]
                    && c.fields[1].value == false
                    && c.fields[2].value == serde_json::json!([])
            })
        });
        press(&mut stage, "Looks right", Key::Enter);
        stage.until("reviewed", |_| store(&world).get(&id).unwrap().reviewed);
    }
}

fn asking(file: std::path::PathBuf) -> Alone {
    let mut requester = Requester::default();
    let mut asked = false;
    alone((640.0, 520.0), move |ui, services| {
        let ctx = ui.ctx().clone();
        if !std::mem::replace(&mut asked, true) {
            requester.ask(&ctx, services, vec![job(&file, Want::Transcript)]);
        }
        requester.show(&ctx, services);
    })
}

#[test]
fn the_download_window_is_answered_without_a_mouse() {
    for look in [Look::default(), TINY] {
        let world = World::new();
        let file = capture(&world, "Harbour meeting");
        let mut stage = world.open_as(asking(file.clone()), look);
        stage.wait_for("Download and transcribe");
        stage.settle();
        assert_eq!(focused(&stage), "Download and transcribe");
        let names = check(&mut stage);
        // The list of parts has no control, so it is a stop of its own when it scrolls.
        let scrolls = names.iter().any(|n| n.contains("scroll with the arrow"));
        assert_eq!(scrolls, look.size.is_some(), "{names:?}");
        if scrolls {
            let top = |s: &Stage| {
                let mut all = s.h.query_all_by_label_contains("Speech engine");
                all.next().unwrap().rect().top()
            };
            tab_to(&mut stage, "Download needed, scroll");
            let before = top(&stage);
            stage.key(NONE, Key::ArrowDown);
            assert!(top(&stage) < before - 20.0);
            stage.key(NONE, Key::ArrowUp);
            assert_eq!(top(&stage), before);
        }
        press(&mut stage, "Choose another model", Key::Enter);
        stage.wait_for("Choose a speech model");
        check(&mut stage);
        press(&mut stage, "Back", Key::Enter);
        stage.wait_for("Download needed");
        press(&mut stage, "Download and transcribe", Key::Enter);
        stage.wait_for("Continue in the background");
        check(&mut stage);
        press(&mut stage, "Stop the download", Key::Space);
        stage.until("stopped", |_| queue(&world).list(State::Waiting).is_empty());

        let mut stage = world.open_as(asking(file), look);
        stage.wait_for("Download needed");
        stage.key(NONE, Key::Escape);
        stage.until("Escape is not now", |s| {
            !s.has("Download needed") && queue(&world).list(State::Waiting).is_empty()
        });
    }
}

#[test]
fn background_work_is_run_without_a_mouse() {
    for look in [Look::default(), TINY] {
        let world = World::new();
        let queue = queue(&world);
        let add = |name: &str| queue.add(job(&capture(&world, name), Want::Text)).unwrap();
        let failed = queue.claim(&add("Old scan")).unwrap().unwrap();
        queue.fail(failed, "The file is damaged").unwrap();
        let done = queue.claim(&add("Crew list")).unwrap().unwrap();
        queue.finish(done).unwrap();
        add("Tide table");
        let mut stage = world.open_as(WorkPage::default(), look);
        stage.wait_for("Tide table.png");
        let names = check(&mut stage);
        assert!(place(&names, "Pause") < place(&names, "Cancel: Tide table"));
        assert!(place(&names, "Try again: Old scan") < place(&names, "Show: Crew list"));
        press(&mut stage, "Pause", Key::Space);
        stage.until("paused", |_| queue.is_paused());
        press(&mut stage, "Cancel: Tide table", Key::Enter);
        stage.until("cancelled", |_| queue.list(State::Waiting).is_empty());
        press(&mut stage, "Remove from list: Old scan", Key::Enter);
        stage.until("gone", |_| queue.list(State::Failed).is_empty());
    }
}

#[test]
fn text_and_ai_is_set_without_a_mouse() {
    for look in [Look::default(), TINY] {
        let world = World::new();
        let mut stage = world.open_as(SettingsPage::default(), look);
        stage.click("Text and AI");
        stage.wait_for("Transcripts");
        stage.settle();
        let names = check(&mut stage);
        assert!(place(&names, "Online service: Off") < place(&names, "Copy the configuration"));
        let ai = || world.services.settings.get().ai;
        press(&mut stage, "Online service: Claude", Key::Space);
        stage.wait_for("Sound is never sent.");
        assert_eq!(focused(&stage), "Not now", "the safe answer first");
        let names = stage.walk();
        assert!(names.iter().any(|n| n == "Use Claude"), "{names:?}");
        stage.key(NONE, Key::Escape);
        assert!(!stage.has("Sound is never sent.") && ai().online.service.is_none());
        stage.steps(2);
        assert_eq!(focused(&stage), "Online service: Claude");
        stage.key(NONE, Key::Space);
        press(&mut stage, "Use Claude", Key::Enter);
        stage.until("chosen", |_| ai().online.service.is_some());
        stage.settle();
        check(&mut stage);
    }
}

#[test]
fn folder_rules_are_written_without_a_mouse() {
    for look in [Look::default(), TINY] {
        let world = World::new();
        let folder = world.folder.path().join("Delivery notes");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("note.png"), b"made up").unwrap();
        let mut stage = world.open_as(RulesPage::new(Some(folder.clone())), look);
        stage.wait_for("2. What should come out");
        stage.settle();
        check(&mut stage);
        press(&mut stage, "Add a value to find", Key::Enter);
        tab_to(&mut stage, "Name of field 1");
        stage.type_in("Name of field 1", "lines");
        // A list of kinds: the last one is the table, which asks for its columns.
        press(&mut stage, "Type of field 1", Key::Enter);
        press(&mut stage, "Table", Key::Enter);
        stage.wait_for("Columns of field 1");
        stage.type_in("Columns of field 1", "what, count");
        check(&mut stage);
        press(&mut stage, "Save the rules", Key::Enter);
        stage.wait_for("The rules are saved.");
        let saved = rules::Rules::load(&folder).unwrap();
        assert_eq!(saved.fields[0].columns, ["what", "count"]);
        press(&mut stage, "Convert new files in this folder", Key::Space);
        stage.wait_for("Only new files");
        assert_eq!(focused(&stage), "Only new files");
        assert_eq!(stage.walk().len(), 2, "nothing behind it");
        stage.key(NONE, Key::Escape);
        assert!(!stage.has("Only new files"));
        assert!(world.services.settings.get().ai.watched.is_empty());
    }
}

#[test]
fn several_captures_are_chosen_without_a_mouse() {
    let world = World::new();
    for (i, name) in ["Berth 0", "Berth 1", "Berth 2", "Berth 3"]
        .iter()
        .enumerate()
    {
        let file = world.capture(name, &crate::testing::planner(i as u8 * 9));
        world.leave(&file, i as i64 * 5, name);
    }
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Berth 3, ");
    stage.settle();
    tab_to(&mut stage, "Berth 0, ");
    let shift = Modifiers::SHIFT;
    stage.key(shift, Key::ArrowRight);
    stage.key(shift, Key::ArrowRight);
    stage.wait_for("3 captures chosen");
    stage.key(shift, Key::ArrowLeft);
    stage.wait_for("2 captures chosen");
    stage.key(NONE, Key::Escape);
    stage.until("none", |s| !s.has("captures chosen"));
    assert!(focused(&stage).starts_with("Berth 1, "));

    // Ctrl with an arrow only moves, and Ctrl+Space chooses.
    let ctrl = Modifiers::COMMAND;
    stage.key(ctrl, Key::Space);
    stage.key(ctrl, Key::ArrowRight);
    stage.key(ctrl, Key::ArrowRight);
    assert!(focused(&stage).starts_with("Berth 3, "));
    stage.key(ctrl, Key::Space);
    stage.wait_for("2 captures chosen");
    let chosen = |s: &Stage, name: &str| {
        let toggled = eframe::egui::accesskit::Toggled::True;
        let mut all = s.h.query_all_by_label_contains(name);
        all.any(|n| n.accesskit_node().toggled() == Some(toggled))
    };
    assert!(chosen(&stage, "Berth 1, ") && chosen(&stage, "Berth 3, "));
    assert!(!chosen(&stage, "Berth 2, "));
    check_actions(&mut stage);
    press(&mut stage, "Choose none", Key::Enter);
    stage.until("none", |s| !s.has("captures chosen"));
    stage.steps(3);
    assert!(focused(&stage).starts_with("Berth 3, "), "back in the list");
}

/// The actions for several captures come after the captures.
fn check_actions(stage: &mut Stage) {
    let mut names = stage.walk();
    // The round started somewhere in the window.
    let first = place(&names, "Search the history");
    names.rotate_left(first);
    let list = place(&names, "Berth");
    for name in ["Get the text", "Describe and tag", "Choose none"] {
        assert!(place(&names, name) > list, "{names:?}");
    }
}
