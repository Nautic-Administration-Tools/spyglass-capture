//! The editor as a user meets it, without a window.
mod common;
use common::{annotation, Setup, Stage};
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, TouchPhase, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use spyglass_core::{
    document::{Cover, Document, Shape},
    Rect,
};
use spyglass_editor::{EditorAction, Offers, SaveState, Tool};

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

fn open() -> Stage {
    Setup::default().open()
}

#[test]
fn it_opens_with_a_placeholder_and_then_shows_the_picture() {
    let mut s = Setup::default().unopened();
    assert!(!s.editor().is_ready());
    s.settle();
    let at = s.at(700.0, 20.0) + Vec2::new(0.5, 0.5);
    let shown = s.picture().pixel(at.x as u32, at.y as u32).unwrap();
    assert_eq!(shown, [22, 37, 61, 255], "the dark title of the picture");
    assert!(s.take_actions().is_empty(), "looking changes nothing");
}

#[test]
fn drawing_selects_saves_and_undoes() {
    let mut s = open();
    s.click("Arrow");
    s.drag((300.0, 400.0), (420.0, 250.0));
    assert!(matches!(s.last(), Shape::Arrow { .. }));
    let actions = s.take_actions();
    assert_eq!(
        actions,
        [EditorAction::Autosave(s.document().clone())],
        "one save per change"
    );
    assert!(s.has("Saving edits"));
    s.h.state_mut().editor.set_save_state(SaveState::Saved);
    s.steps(2);
    assert!(s.has("Edits saved"));
    s.click("Blue");
    assert_eq!(s.document().annotations[0].style.color, [37, 99, 235, 255]);
    s.click("Thick");
    s.key(CTRL, Key::Z);
    s.key(CTRL, Key::Z);
    s.key(CTRL, Key::Z);
    assert_eq!(s.count(), 0);
    s.key(CTRL, Key::Y);
    s.key(CTRL | Modifiers::SHIFT, Key::Z);
    s.click("Redo");
    assert_eq!(s.document().annotations[0].style.color, [37, 99, 235, 255]);
    let saves = s.take_actions();
    assert_eq!(saves.len(), 8);
    assert_eq!(
        saves.last(),
        Some(&EditorAction::Autosave(s.document().clone()))
    );
}

#[test]
fn the_picture_on_screen_follows_the_drawing() {
    let mut s = open();
    let look = |s: &mut Stage| {
        let at = s.at(600.0, 420.0);
        s.picture().pixel(at.x as u32, at.y as u32).unwrap()
    };
    let before = look(&mut s);
    s.click("Hide");
    s.press_and_move((300.0, 100.0), (1000.0, 700.0));
    assert_eq!(
        look(&mut s),
        [0, 0, 0, 255],
        "while a large area is dragged"
    );
    s.key(NONE, Key::Escape);
    assert_eq!(look(&mut s), before);
    s.event(Event::WindowFocused(false));
    s.drag((500.0, 380.0), (700.0, 460.0));
    assert_eq!(look(&mut s), [0, 0, 0, 255]);
    s.key(NONE, Key::Delete);
    assert_eq!(look(&mut s), before);
}

#[test]
fn letters_choose_tools_but_not_while_typing() {
    let mut s = open();
    for tool in Tool::all() {
        let key = Key::from_name(&tool.key().to_string()).unwrap();
        s.key(NONE, key);
        assert_eq!(s.editor().tool(), tool);
    }
    s.key(NONE, Key::T);
    s.click_at(500.0, 600.0);
    s.key(NONE, Key::B);
    s.event(Event::Text("b".into()));
    assert_eq!(s.editor().tool(), Tool::Text);
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "b"));
}

#[test]
fn text_is_typed_in_place_with_lines_and_ime() {
    let mut s = open();
    s.key(NONE, Key::T);
    s.click_at(500.0, 600.0);
    s.event(Event::Text("Wrong".into()));
    s.key(NONE, Key::Enter);
    s.event(Event::Ime(egui::ImeEvent::Commit("船".into())));
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "Wrong\n船"));
    // A colour while typing keeps the text open.
    s.click("Green");
    s.event(Event::Text("!".into()));
    s.key(NONE, Key::Escape);
    assert_eq!(s.document().annotations[0].style.color, [34, 160, 84, 255]);
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "Wrong\n船!"));
    assert_eq!(s.editor().tool(), Tool::Text, "Escape ended only the text");

    s.key(NONE, Key::V);
    s.click_at(515.0, 602.0);
    s.click_with(515.0, 602.0, PointerButton::Primary);
    s.click_with(515.0, 602.0, PointerButton::Primary);
    s.key(CTRL, Key::A);
    s.event(Event::Text("Right".into()));
    // A click on the picture ends it.
    s.click_at(900.0, 700.0);
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "Right"));
    assert_eq!(s.count(), 1);
    s.key(CTRL, Key::Z);
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "Wrong\n船!"));
}

#[test]
fn copy_ends_the_text_and_saves_first() {
    let mut s = open();
    s.key(NONE, Key::T);
    s.click_at(500.0, 600.0);
    s.event(Event::Text("Late".into()));
    s.take_actions();
    s.click("Copy the picture");
    let actions = s.take_actions();
    assert_eq!(
        actions,
        [
            EditorAction::Autosave(s.document().clone()),
            EditorAction::Copy
        ]
    );
    assert!(matches!(s.last(), Shape::Text { text, .. } if text == "Late"));
}

#[test]
fn closing_never_loses_a_text_in_progress() {
    let mut s = open();
    s.key(NONE, Key::T);
    s.click_at(500.0, 600.0);
    s.event(Event::Text("Late".into()));
    let document = s.h.state_mut().editor.finish().expect("must be saved");
    assert_eq!(document.annotations.len(), 1);
    s.key(CTRL, Key::W);
    assert_eq!(s.take_actions().last(), Some(&EditorAction::Close));
}

#[test]
fn escape_never_closes_or_discards() {
    let mut s = open();
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    for _ in 0..6 {
        s.key(NONE, Key::Escape);
    }
    assert_eq!((s.count(), s.editor().tool()), (1, Tool::Select));
    let only_saves = |a: &EditorAction| matches!(a, EditorAction::Autosave(_));
    assert!(s.take_actions().iter().all(only_saves));
}

#[test]
fn ctrl_c_copies_the_picture_and_ctrl_v_the_shape() {
    let mut s = open();
    s.event(Event::Copy);
    assert_eq!(s.take_actions(), [EditorAction::Copy]);
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    s.take_actions();
    s.event(Event::Copy);
    assert_eq!(s.take_actions(), [EditorAction::Copy]);
    s.event(Event::Paste("something else".into()));
    let release = |s: &mut Stage| {
        s.h.key_up_modifiers(CTRL, Key::V);
        s.steps(3);
    };
    release(&mut s);
    assert_eq!(s.count(), 2);
    release(&mut s);
    assert_eq!(s.count(), 3, "an unreadable clipboard gives no paste event");
    s.event(Event::Cut);
    assert_eq!(s.count(), 2);
}

#[test]
fn arrows_nudge_and_control_resizes() {
    let mut s = open();
    // Otherwise a nudge is one pixel on screen, which is more in the picture.
    s.key(CTRL, Key::Num1);
    s.settle();
    s.click("Hide");
    s.drag((400.0, 250.0), (600.0, 350.0));
    let area = |s: &Stage| match s.last() {
        Shape::Redact { area, .. } => *area,
        _ => unreachable!(),
    };
    let before = area(&s);
    s.key(NONE, Key::ArrowRight);
    s.key(Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(area(&s).x, before.x + 1);
    assert_eq!(area(&s).y, before.y + 10);
    s.key(CTRL, Key::ArrowLeft);
    assert_eq!(area(&s).width, before.width - 1);
}

#[test]
fn another_colour_comes_from_the_grid_or_a_code() {
    let mut s = open();
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    s.click("Another colour");
    s.click("Dark turquoise");
    let picked = s.document().annotations[0].style.color;
    assert!(picked[0] < picked[2] && picked[1] > 60, "{picked:?}");
    assert!(!s.has("Dark turquoise"), "the choice closes the menu");
    s.click("Another colour");
    s.h.get_by_label("Colour code").focus();
    s.steps(2);
    s.key(CTRL, Key::A);
    s.event(Event::Text("#12ab9F".into()));
    assert_eq!(s.document().annotations[0].style.color, [18, 171, 159, 255]);
    assert_eq!(s.editor().tool(), Tool::Box, "letters went to the field");
}

#[test]
fn hide_is_solid_unless_chosen_and_warns() {
    let mut s = open();
    s.click("Hide");
    let warning = "Not safe for secrets. Use Solid.";
    assert!(!s.has(warning));
    s.drag((690.0, 130.0), (930.0, 170.0));
    assert!(matches!(
        s.last(),
        Shape::Redact {
            cover: Cover::Solid,
            ..
        }
    ));
    s.click("Blur");
    assert!(s.has(warning));
    assert!(matches!(
        s.last(),
        Shape::Redact {
            cover: Cover::Blur,
            ..
        }
    ));
}

/// The picture here looks safe, but the file in the folder is still the original.
#[test]
fn who_hides_something_learns_that_the_file_keeps_it() {
    let mut s = open();
    let told = "Edits saved. The original file still shows what you hid.";
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    s.h.state_mut().editor.set_save_state(SaveState::Saved);
    s.steps(2);
    assert!(s.has("Edits saved") && !s.has(told));
    s.click("Hide");
    s.drag((690.0, 130.0), (930.0, 170.0));
    s.h.state_mut().editor.set_save_state(SaveState::Saved);
    s.steps(2);
    assert!(s.has(told));
}

#[test]
fn messages_are_spoken_and_saving_is_not() {
    let live = |s: &Stage, text: &str| {
        let node = s.h.get_by_label(text);
        node.accesskit_node().live() != egui::accesskit::Live::Off
    };
    let mut s = open();
    s.h.state_mut().editor.notify("Copied");
    s.steps(3);
    assert!(live(&s, "Copied"));
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    s.steps(150);
    assert!(!live(&s, "Saving edits"));
    let why = "The edits could not be saved.";
    let failed = SaveState::Failed(why.into());
    s.h.state_mut().editor.set_save_state(failed);
    s.steps(3);
    assert!(live(&s, why));
}

#[test]
fn the_main_actions_have_the_order_of_the_panel() {
    let s = open();
    let left = |name: &str| s.h.get_by_label(name).rect().left();
    let names = [
        "Copy the picture",
        "Save as a new file",
        "Overwrite the capture",
        "Share",
        "Pin on top",
    ];
    assert!(names.windows(2).all(|two| left(two[0]) < left(two[1])));
}

#[test]
fn crop_can_be_drawn_and_taken_back() {
    let mut s = open();
    s.click("Crop");
    s.drag((300.0, 200.0), (900.0, 600.0));
    let crop = s.document().crop.expect("cropped");
    assert!((crop.width as i32 - 600).abs() <= 3, "{crop:?}");
    s.key(NONE, Key::Enter);
    s.settle();
    assert_eq!(s.editor().tool(), Tool::Select);
    s.click("Crop");
    s.settle();
    s.click("Show everything");
    assert_eq!(s.document().crop, None);
    s.key(CTRL, Key::Z);
    assert_eq!(s.document().crop, Some(crop));
}

#[test]
fn wheel_zooms_around_the_pointer_and_middle_button_pans() {
    let mut s = open();
    let at = s.at(1000.0, 500.0);
    s.event(Event::PointerMoved(at));
    s.h.event_modifiers(
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            source: egui::MouseWheelSource::Wheel,
            delta: Vec2::new(0.0, 5.0),
            phase: TouchPhase::Move,
            modifiers: CTRL,
        },
        CTRL,
    );
    s.steps(30);
    s.settle();
    let now = s.at(1000.0, 500.0);
    assert!((now - at).length() < 4.0, "{at:?} {now:?}");
    assert!(s.at(1010.0, 500.0).x - now.x > 8.0, "larger than before");

    let press = |s: &mut Stage, pos, pressed| {
        s.event(Event::PointerButton {
            pos,
            button: PointerButton::Middle,
            pressed,
            modifiers: NONE,
        });
    };
    press(&mut s, at, true);
    s.event(Event::PointerMoved(at + Vec2::new(-60.0, -40.0)));
    press(&mut s, at + Vec2::new(-60.0, -40.0), false);
    let moved = s.at(1000.0, 500.0) - now;
    assert!(
        (moved - Vec2::new(-60.0, -40.0)).length() < 1.5,
        "{moved:?}"
    );
    s.key(CTRL, Key::Num0);
    s.settle();
    assert!((s.at(1000.0, 500.0) - at).length() < 1.0, "it fits again");
    assert_eq!(s.count(), 0);
}

#[test]
fn space_pans_instead_of_drawing() {
    let mut s = open();
    s.key(CTRL, Key::Num1);
    s.settle();
    s.key(NONE, Key::B);
    let before = s.at(700.0, 450.0);
    s.h.key_down(Key::Space);
    s.steps(2);
    let from = s
        .editor()
        .position_on_screen(spyglass_core::Point { x: 700.0, y: 450.0 });
    s.press_and_move((700.0, 450.0), (650.0, 450.0));
    s.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: NONE,
    });
    s.h.key_up(Key::Space);
    s.steps(2);
    assert_eq!(s.count(), 0);
    let moved = s.at(700.0, 450.0) - before;
    assert!((moved.x + 50.0).abs() < 2.0, "{moved:?}");
}

#[test]
fn every_control_has_a_name_and_the_keyboard_reaches_it() {
    let mut s = Setup {
        size: Vec2::new(900.0, 600.0),
        ..Setup::default()
    }
    .open();
    s.click("Box");
    s.drag((300.0, 200.0), (600.0, 300.0));
    let mut reached = std::collections::BTreeSet::new();
    for _ in 0..60 {
        s.key(NONE, Key::Tab);
        let focused = s.h.root().children_recursive().find(|n| n.is_focused());
        let name = focused.and_then(|n| n.accesskit_node().label());
        reached.insert(name.expect("focus is on something with a name"));
    }
    for name in [
        "Select",
        "Crop",
        "More shapes",
        "Undo",
        "Red",
        "Another colour",
        "Medium",
        "Filled",
        "Delete",
        "Zoom in",
        "Fit in the window",
        "Save as a new file",
        "Overwrite the capture",
        "Share",
        "Pin on top",
        "Copy the picture",
    ] {
        assert!(reached.contains(name), "{name} in {reached:?}");
    }
    assert!(reached
        .iter()
        .any(|n| n.starts_with("Selected: box. Picture with 1 shape.")));
    // Draw without a mouse.
    let mut s = open();
    s.key(NONE, Key::E);
    s.key(NONE, Key::Enter);
    assert!(matches!(s.last(), Shape::Ellipse { .. }));
}

#[test]
fn right_click_and_more_shapes_open_menus() {
    let mut s = open();
    s.click("More shapes");
    s.click("Line");
    assert_eq!(s.editor().tool(), Tool::Line);
    s.drag((300.0, 200.0), (600.0, 300.0));
    s.key(NONE, Key::Escape);
    s.click_with(450.0, 250.0, PointerButton::Secondary);
    s.steps(3);
    let all: Vec<_> = s.h.query_all_by_label("Duplicate").collect();
    assert_eq!(all.len(), 2, "in the bar and in the menu");
    all[1].click();
    s.steps(4);
    assert_eq!(s.count(), 2);
}

#[test]
fn everything_fits_a_small_window() {
    for (size, scale) in [
        (Vec2::new(900.0, 600.0), 1.0),
        (Vec2::new(600.0, 400.0), 1.5),
        // 900 x 600 pixels at 200%.
        (Vec2::new(450.0, 300.0), 2.0),
    ] {
        let mut s = Setup {
            size,
            scale,
            ..Setup::default()
        }
        .open();
        for tool in Tool::all() {
            s.h.state_mut().editor.set_tool(tool);
            s.steps(3);
            if tool != Tool::Select && tool != Tool::Crop && tool != Tool::Text {
                s.drag((400.0, 300.0), (600.0, 500.0));
            }
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut buttons: Vec<egui::Rect> = Vec::new();
            let space = s.at(1400.0, 900.0).y - s.at(0.0, 0.0).y;
            assert!(
                space > 60.0,
                "{tool:?}: only {space} points for the picture"
            );
            for node in s.h.root().children_recursive() {
                if node.accesskit_node().role() != egui::accesskit::Role::Button {
                    continue;
                }
                let (r, name) = (node.rect(), node.accesskit_node().label());
                // The bar with settings scrolls when the window is very narrow.
                let scrolls = size.x < 500.0 && (100.0..140.0).contains(&r.center().y);
                assert!(
                    window.contains_rect(r) || scrolls,
                    "{tool:?} {name:?} {r:?} {size:?}"
                );
                for other in &buttons {
                    let shared = r.shrink(0.6).intersects(other.shrink(0.6));
                    assert!(!shared, "{tool:?} {name:?} covers another button");
                }
                buttons.push(r);
            }
        }
    }
}

#[test]
fn the_host_decides_what_is_offered_and_reports_problems() {
    let mut s = open();
    s.h.state_mut().editor.set_offers(Offers {
        save_as: true,
        overwrite: false,
        share: false,
        pin: false,
    });
    let why = "The edits could not be saved. Keep the editor open and try again.";
    s.h.state_mut()
        .editor
        .set_save_state(SaveState::Failed(why.into()));
    s.steps(3);
    assert!(
        !s.has("Share") && !s.has("Overwrite the capture") && !s.has("Pin on top") && s.has(why)
    );
    s.h.state_mut().editor.set_save_state(SaveState::Unchanged);
    s.h.state_mut().editor.notify("Copied");
    s.steps(3);
    assert!(s.has("Copied"));
    s.steps(150);
    assert!(!s.has("Copied"));
}

#[test]
fn an_earlier_document_opens_as_it_was() {
    let area = Rect::new(300, 200, 100, 80);
    let document = Document {
        annotations: vec![annotation(
            7,
            Shape::Redact {
                area,
                cover: Cover::Solid,
            },
            [0, 0, 0, 255],
            4.0,
        )],
        crop: Some(Rect::new(200, 100, 900, 600)),
        next_id: 8,
    };
    let mut s = Setup {
        document: document.clone(),
        ..Setup::default()
    }
    .open();
    assert_eq!(s.document(), &document);
    let at = s.at(350.0, 240.0);
    assert_eq!(
        s.picture().pixel(at.x as u32, at.y as u32),
        Some([0, 0, 0, 255])
    );
    s.click_at(350.0, 240.0);
    assert!(s.has("Solid"), "the click selected it");
    assert!(s.take_actions().is_empty());
}

fn host_button(label: &'static str) -> spyglass_editor::HostButton {
    spyglass_editor::HostButton {
        icon: spyglass_ui_model::icons::Icon::Folder,
        label,
        tip: "",
        selected: false,
        enabled: true,
    }
}

#[test]
fn a_panel_of_the_host_takes_the_place_of_the_properties_until_something_is_chosen() {
    let mut s = open();
    assert!(s.has("Effects") || s.has("Nothing selected"));
    assert!(!s.h.state_mut().editor.take_wants_properties());
    s.h.state_mut().editor.set_beside(true);
    s.steps(3);
    assert!(!s.has("Nothing selected") && s.has("Properties"));
    assert!(!s.h.state_mut().editor.take_wants_properties());

    s.click("Arrow");
    assert!(s.h.state_mut().editor.take_wants_properties(), "a tool");
    assert!(!s.h.state_mut().editor.take_wants_properties(), "only once");
    s.click("Arrow");
    assert!(s.h.state_mut().editor.take_wants_properties(), "once more");
    s.drag((300.0, 400.0), (420.0, 250.0));
    s.click("Select");
    s.click_at(800.0, 800.0);
    s.h.state_mut().editor.take_wants_properties();
    s.click_at(360.0, 325.0);
    assert!(s.h.state_mut().editor.take_wants_properties(), "a shape");
    s.click("Properties");
    assert!(s.h.state_mut().editor.take_wants_properties(), "by name");
}

#[test]
fn the_buttons_of_a_host_wrap_beside_a_panel() {
    for width in [420.0, 560.0, 700.0, 780.0] {
        let mut s = Setup {
            size: Vec2::new(width, 680.0),
            ..Setup::default()
        }
        .open();
        let lead = ["History", "Open file", "New capture", "Text and tags"].map(host_button);
        s.h.state_mut().editor.set_lead(lead.to_vec());
        s.h.state_mut().editor.set_beside(true);
        s.steps(4);
        for name in [
            "History",
            "Text and tags",
            "More shapes",
            "Undo",
            "Redo",
            "Properties",
        ] {
            let rect = s.h.get_by_label(name).rect();
            assert!(
                rect.left() >= 0.0 && rect.right() <= width,
                "{name} at {width}: {rect:?}"
            );
        }
    }
}
