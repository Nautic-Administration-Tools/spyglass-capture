//! Every window with only the keyboard, with a screen reader, and in a small window.
mod ai;

use crate::{
    demo,
    edit::EditPage,
    history::HistoryPage,
    page::Page,
    settings::SettingsPage,
    share::SharePage,
    studio::page,
    testing::{planner, Stage, View as Look, World},
    theme,
};
use eframe::egui::{accesskit::Role, vec2, Key, Modifiers, Theme};
use egui_kittest::kittest::{NodeT, Queryable};
use spyglass_ui_model::{
    commands::Available,
    palette::{contrast, palette},
    studio::{Status, View},
};
use std::path::PathBuf;

const NONE: Modifiers = Modifiers::NONE;

/// 900 x 600 pixels at 200%.
const TINY: Look = Look {
    size: Some(vec2(450.0, 300.0)),
    scale: 2.0,
    theme: Theme::Light,
};

/// Tab reaches everything that can be used, and everything it reaches has a name.
fn check(stage: &mut Stage) -> Vec<String> {
    let reached = stage.walk();
    for name in stage.usable() {
        assert!(reached.contains(&name), "Tab skips “{name}”: {reached:?}");
    }
    reached
}

fn place(names: &[String], name: &str) -> usize {
    let found = names.iter().position(|n| n.starts_with(name));
    found.unwrap_or_else(|| panic!("no “{name}” in {names:?}"))
}

fn everything() -> Status {
    Status {
        available: Available::ALL,
        ..demo::status()
    }
}

#[test]
fn text_and_controls_stand_out_in_light_and_dark() {
    for p in [palette(false), palette(true)] {
        for back in [p.window, p.surface, p.base, p.hover] {
            for ink in [p.text, p.muted, p.accent, p.good, p.warn, p.bad] {
                assert!(contrast(ink, back) >= 4.5, "text {ink:?} on {back:?}");
            }
            let edge = contrast(theme::edge(p), back);
            assert!(edge >= 3.0, "the edge of a control on {back:?}: {edge:.2}");
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5);
        assert!(contrast(p.on_accent, theme::pressed(p)) >= 4.5);
    }
}

#[test]
fn home_starts_with_the_search_and_ends_with_quit() {
    let world = World::with(everything(), |_| {});
    std::fs::create_dir_all(world.services.paths.data()).unwrap();
    std::fs::write(world.services.paths.history_file(), "").unwrap();
    for look in [Look::default(), TINY] {
        let mut stage = world.open_as(PageBox(page(View::Home)), look);
        stage.wait_for("Quit Spyglass Capture");
        let names = check(&mut stage);
        assert_eq!(names.last().unwrap(), "Quit Spyglass Capture", "{names:?}");
        stage.type_in("Search all actions", "window");
        stage.key(NONE, Key::Escape);
        assert!(stage.has("Copy text from screen"), "Escape ends the search");
    }
}

/// Lets a boxed page stand in for a page.
struct PageBox(Box<dyn Page>);
impl Page for PageBox {
    fn title(&self) -> String {
        self.0.title()
    }
    fn size(&self) -> eframe::egui::Vec2 {
        self.0.size()
    }
    fn shows(&self, view: &View) -> bool {
        self.0.shows(view)
    }
    fn show(
        &mut self,
        ui: &mut eframe::egui::Ui,
        services: &std::sync::Arc<crate::services::Services>,
    ) -> Vec<crate::page::Wish> {
        self.0.show(ui, services)
    }
}

#[test]
fn the_settings_and_plugins_work_with_the_keyboard() {
    for look in [Look::default(), TINY] {
        let world = World::with(everything(), |_| {});
        let mut stage = world.open_as(SettingsPage::default(), look);
        stage.settle();
        stage.click("Advanced: show more settings");
        stage.key(NONE, Key::Escape);
        let names = check(&mut stage);
        assert!(place(&names, "Theme: Light") < place(&names, "JPEG quality"));
        stage.type_in("Search all settings", "jpg");
        stage.key(NONE, Key::Escape);
        assert!(stage.has("Theme"), "Escape ends the search");
        stage.click("Plugins");
        stage.wait_for("No plugins yet");
        check(&mut stage);
    }
}

fn filled(count: usize) -> World {
    let world = World::new();
    for i in 0..count {
        let file = world.capture(&format!("Berth {i}"), &planner(i as u8 * 9));
        world.leave(&file, i as i64 * 5, &format!("Berth {i}"));
    }
    world
}

#[test]
fn the_history_goes_from_search_to_captures_to_actions() {
    let world = filled(12);
    for look in [Look::default(), TINY] {
        let mut stage = world.open_as(HistoryPage::default(), look);
        stage.wait_for("Berth 0, ");
        stage.settle();
        let names = stage.walk();
        let captures = names.iter().filter(|n| n.starts_with("Berth")).count();
        assert_eq!(captures, 1, "the arrow keys walk through them: {names:?}");
        let (search, first) = (
            place(&names, "Search the history"),
            place(&names, "Berth 0"),
        );
        assert!(search < first && first < place(&names, "Copy"), "{names:?}");
        assert!(first < place(&names, "Delete"));
    }
}

fn front(stage: &Stage) -> String {
    let dialog = stage.h.get_by_role(Role::Dialog);
    assert!(dialog.accesskit_node().is_modal());
    dialog.accesskit_node().label().unwrap_or_default()
}

fn focused(stage: &Stage) -> String {
    let all = stage.h.root().children_recursive();
    let node = all.into_iter().find(|n| n.is_focused());
    node.and_then(|n| n.accesskit_node().label())
        .unwrap_or_default()
}

#[test]
fn a_question_takes_the_keyboard_and_gives_it_back() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let bad = world.folder.path().join("bad.sxcu");
    std::fs::write(&bad, "{}").unwrap();
    *world.desktop.file.lock().unwrap() = Some(bad);
    for look in [Look::default(), TINY] {
        let mut stage = world.open_as(SharePage::of_file(file.clone()), look);
        stage.wait_for("Choose folder");
        stage.settle();
        while focused(&stage) != "Add from file" {
            stage.key(NONE, Key::Tab);
        }
        stage.key(NONE, Key::Enter);
        stage.wait_for("This file was not added");
        assert_eq!(front(&stage), "This file was not added");
        assert_eq!(focused(&stage), "Close");
        assert_eq!(stage.walk(), ["Close"], "nothing behind it can be reached");
        stage.key(NONE, Key::Escape);
        assert!(!stage.has("This file was not added"));
        stage.steps(2);
        assert_eq!(focused(&stage), "Add from file");
        check(&mut stage);
    }
}

#[test]
fn an_effect_can_be_set_and_left_with_the_keyboard() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open_as(EditPage::new(file), Look::default());
    stage.wait_for("Copy the picture");
    stage.settle();
    stage.click("Effects");
    stage.click("Border");
    stage.wait_for("Preview of Border");
    stage.settle();
    assert_eq!(front(&stage), "Border");
    let names = stage.walk();
    for name in ["Width", "Colour: #", "Make a new capture", "Cancel"] {
        place(&names, name);
    }
    assert!(!names.iter().any(|n| n == "Undo"), "{names:?}");
    stage.key(NONE, Key::Escape);
    assert!(!stage.has("Make a new capture"));
    stage.steps(2);
    assert!(focused(&stage).starts_with("Picture with 0 shapes"));
}

#[test]
fn results_and_problems_are_spoken() {
    let world = filled(1);
    let mut stage = world.open(HistoryPage::default());
    stage.wait_for("Berth 0, ");
    stage.settle();
    stage.key(NONE, Key::Tab);
    while !focused(&stage).starts_with("Berth 0") {
        stage.key(NONE, Key::Tab);
    }
    stage.click("Copy");
    stage.wait_for("You can paste it now.");
    assert!(stage.is_announced("You can paste it now."));

    let gone: PathBuf = world.folder.path().join("gone.png");
    let mut stage = world.open(EditPage::new(gone));
    stage.wait_for("This capture cannot be opened");
    assert!(stage.is_announced("This capture cannot be opened"));
    assert!(stage.is_announced("gone.png cannot be opened"));
}
