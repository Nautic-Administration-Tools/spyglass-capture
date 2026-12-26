use super::*;
use crate::ai::samples::*;
use crate::testing::World;
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use spyglass_core::ai::State;

fn panel(file: PathBuf) -> Alone {
    let mut panel = TextPanel::new(file);
    alone((340.0, 900.0), move |ui, services| panel.show(ui, services))
}

#[test]
fn nothing_read_offers_to_read_and_the_job_is_queued() {
    let world = World::new();
    let file = capture(&world, "Tide table");
    let mut stage = world.open(panel(file.clone()));
    stage.wait_for("Get the text");
    assert!(stage.has("Describe and tag"));
    pictures(
        &world,
        "panel-empty",
        || panel(file.clone()),
        |s| s.wait_for("Get the text"),
    );
    stage.click("Describe and tag");
    stage.wait_for("Download needed");
    assert!(stage.has("Download and describe"));
    stage.click("Not now");
    stage.until("no job", |_| queue(&world).list(State::Waiting).is_empty());
}

#[test]
fn corrections_are_kept_beside_what_was_found() {
    let world = World::new();
    let file = capture(&world, "Tide table");
    let id = read(&world, &file, |r| {
        r.checks = vec!["Two numbers are hard to read.".into()];
    });
    let mut stage = world.open(panel(file.clone()));
    stage.wait_for("Looks right");
    assert!(stage.has("Two numbers are hard to read."));
    pictures(
        &world,
        "panel-read",
        || panel(file.clone()),
        |s| s.wait_for("Looks right"),
    );
    stage.type_in("Title", " of Friday");
    stage.type_in("Add a tag", "friday");
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("saved", |_| {
        let result = store(&world).get(&id).unwrap();
        result
            .corrected
            .is_some_and(|c| c.tags.len() == 3 && c.title.contains("of Friday"))
    });
    assert_eq!(
        store(&world).get(&id).unwrap().found.title,
        "Harbour notice"
    );
    stage.click("Looks right");
    stage.until("reviewed", |_| store(&world).get(&id).unwrap().reviewed);
    // The page gets shorter when it hears that, so a click before it could miss.
    stage.until("no remark", |s| !s.has("Please check this"));
    stage.click("Copy text");
    stage.wait_for("Copied. You can paste it now.");
    assert!(world.clipboard.text.lock().unwrap().is_some());
    stage.click("Back to what was found");
    stage.until("back", |_| {
        store(&world).get(&id).unwrap().corrected.is_none()
    });
}

fn with_values(r: &mut Reading) {
    let field = |name: &str, value| spyglass_core::ai::result::Field {
        name: name.into(),
        value,
    };
    r.found.fields = vec![
        field("ship", "Aurora".into()),
        field("draught", serde_json::json!(7.2)),
        field("customs", true.into()),
        field("harbours", serde_json::json!(["Alkmaar", "Hoorn"])),
        field("berth", serde_json::Value::Null),
        field(
            "lines",
            serde_json::json!([
                { "what": "rope", "count": "2" }, { "what": "paint", "count": "14" }
            ]),
        ),
    ];
}

#[test]
fn values_of_folder_rules_are_shown_and_corrected() {
    let world = World::new();
    let file = capture(&world, "Delivery note");
    let id = read(&world, &file, with_values);
    let mut stage = world.open(panel(file.clone()));
    stage.wait_for("Value: ship");
    pictures(
        &world,
        "panel-values",
        || panel(file.clone()),
        |s| {
            s.wait_for("Value: ship");
            // Down to the table.
            let last = s.h.get_by_label("Value: lines, add a row");
            last.scroll_to_me();
        },
    );
    stage.type_in("Value: ship", " II");
    stage.type_in("Value: berth", "4");
    stage.click("Value: customs: No");
    stage.type_in("Value: harbours", "\nTexel");
    stage.type_in("Value: lines, row 2, what", " (red)");
    stage.click("Value: lines, add a row");
    stage.type_in("Value: lines, row 3, what", "tar");
    stage.click("Value: lines, remove row 1");
    let value = |name: &str| {
        let result = store(&world).get(&id).unwrap();
        let fields = result.corrected.map(|c| c.fields).unwrap_or_default();
        let field = fields.into_iter().find(|f| f.name == name);
        field.map(|f| f.value).unwrap_or_default()
    };
    let lines = serde_json::json!([
        { "what": "paint (red)", "count": "14" }, { "what": "tar", "count": "" }
    ]);
    stage.until("saved", |_| value("lines") == lines);
    assert_eq!(value("ship"), "Aurora II");
    assert_eq!(value("berth"), "4");
    assert_eq!(value("customs"), false);
    assert_eq!(value("draught"), 7.2);
    assert_eq!(
        value("harbours"),
        serde_json::json!(["Alkmaar", "Hoorn", "Texel"])
    );
    let found = store(&world).get(&id).unwrap().found;
    assert_eq!(found.fields[0].value, "Aurora");
}

#[test]
fn a_change_of_somebody_else_while_typing_is_kept_and_shown() {
    let world = World::new();
    let file = capture(&world, "Tide table");
    let id = read(&world, &file, |_| {});
    let mut stage = world.open(panel(file));
    stage.wait_for("Looks right");
    stage.type_in("Title", " of Friday");
    // An assistant adds a tag before the panel saves.
    store(&world)
        .change(&id, |r| {
            let mut theirs = r.shown().clone();
            theirs.tags.push("theirs".into());
            r.corrected = Some(theirs);
        })
        .unwrap();
    stage.until("both", |_| {
        let shown = store(&world).get(&id).unwrap().shown().clone();
        shown.title == "Harbour notice of Friday" && shown.tags.contains(&"theirs".into())
    });
    stage.wait_for("Remove the tag theirs");
}

#[test]
fn what_was_typed_is_saved_when_the_panel_goes_away() {
    let world = World::new();
    let file = capture(&world, "Tide table");
    let id = read(&world, &file, |_| {});
    let mut stage = world.open(panel(file));
    stage.wait_for("Looks right");
    stage.type_in("Title", " of Friday");
    drop(stage);
    let shown = store(&world).get(&id).unwrap().shown().clone();
    assert_eq!(shown.title, "Harbour notice of Friday");
}
