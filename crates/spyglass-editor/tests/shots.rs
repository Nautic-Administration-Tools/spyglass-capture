//! Pictures of the editor for people to look at. `SPYGLASS_SHOTS=folder cargo test --test shots`
//! writes them. Without the folder nothing happens.
mod common;
use common::{Setup, Stage};
use egui::{Event, Key, Modifiers, PointerButton, Theme, Vec2};
use spyglass_core::Bitmap;
use spyglass_editor::{SaveState, Tool};

const NONE: Modifiers = Modifiers::NONE;

fn save(name: &str, image: &Bitmap) {
    let folder = std::env::var_os("SPYGLASS_SHOTS").expect("checked");
    let path = std::path::PathBuf::from(folder).join(format!("{name}.png"));
    let (w, h) = (image.width(), image.height());
    image::save_buffer(&path, image.pixels(), w, h, image::ColorType::Rgba8).expect("written");
}

fn shot(s: &mut Stage, name: &str) {
    s.settle();
    let picture = s.picture();
    save(name, &picture);
}

/// A bit of everything.
fn draw(s: &mut Stage) {
    let tool = |s: &mut Stage, t| {
        s.h.state_mut().editor.set_tool(t);
        s.steps(2);
    };
    tool(s, Tool::Hide);
    s.drag((692.0, 134.0), (930.0, 166.0));
    s.drag((692.0, 254.0), (930.0, 286.0));
    tool(s, Tool::Highlight);
    s.drag((208.0, 214.0), (520.0, 246.0));
    tool(s, Tool::Ellipse);
    s.drag((1000.0, 170.0), (1300.0, 220.0));
    tool(s, Tool::Step);
    for (x, y) in [(560.0, 310.0), (560.0, 390.0), (560.0, 470.0)] {
        s.click_at(x, y);
    }
    tool(s, Tool::Text);
    s.click_at(700.0, 600.0);
    s.event(Event::Text("Is this berth free?\nPlease check".into()));
    s.key(NONE, Key::Escape);
    tool(s, Tool::Pen);
    s.drag((900.0, 760.0), (1250.0, 730.0));
    tool(s, Tool::Arrow);
    s.drag((720.0, 590.0), (500.0, 260.0));
}

fn idle(s: &mut Stage) {
    s.event(Event::PointerMoved(common::no_pointer()));
    s.steps(4);
}

#[test]
fn write_pictures() {
    if std::env::var_os("SPYGLASS_SHOTS").is_none() {
        return;
    }
    for (theme, end) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let setup = |size: (f32, f32), scale| Setup {
            size: size.into(),
            scale,
            theme,
            ..Setup::default()
        };
        let normal = || setup((1100.0, 720.0), 1.5);

        let mut s = normal().unopened();
        s.steps(1);
        let image = s.picture();
        save(&format!("01-opening-{end}"), &image);
        shot(&mut s, &format!("02-empty-{end}"));

        for tool in Tool::all() {
            if theme == Theme::Dark && tool != Tool::Arrow {
                continue;
            }
            s.h.state_mut().editor.set_tool(tool);
            shot(&mut s, &format!("03-tool-{}-{end}", tool.label()));
        }

        let mut s = normal().open();
        draw(&mut s);
        idle(&mut s);
        s.h.state_mut().editor.set_save_state(SaveState::Saved);
        shot(&mut s, &format!("04-drawn-{end}"));
        s.h.state_mut().editor.set_tool(Tool::Select);
        s.click_at(560.0, 390.0);
        shot(&mut s, &format!("05-step-selected-{end}"));
        s.click_with(760.0, 600.0, PointerButton::Primary);
        s.click_with(760.0, 600.0, PointerButton::Primary);
        s.steps(3);
        shot(&mut s, &format!("06-text-edited-{end}"));
        s.key(NONE, Key::Escape);
        s.click_at(800.0, 150.0);
        shot(&mut s, &format!("07-hide-solid-{end}"));
        s.click("Pixelate");
        idle(&mut s);
        shot(&mut s, &format!("08-hide-warning-{end}"));
        s.click("Crop");
        s.settle();
        s.press_and_move((190.0, 70.0), (980.0, 520.0));
        shot(&mut s, &format!("09-crop-drag-{end}"));
        s.event(Event::WindowFocused(false));
        s.h.state_mut().editor.set_save_state(SaveState::Saved);
        shot(&mut s, &format!("10-crop-{end}"));
        s.key(NONE, Key::Enter);
        shot(&mut s, &format!("11-crop-done-{end}"));

        let mut s = normal().open();
        s.click("Box");
        s.drag((400.0, 170.0), (640.0, 290.0));
        s.click("Another colour");
        shot(&mut s, &format!("12-custom-colour-{end}"));
        s.key(NONE, Key::Escape);
        s.click("More shapes");
        shot(&mut s, &format!("13-more-shapes-{end}"));
        s.key(NONE, Key::Escape);
        s.click_with(400.0, 230.0, PointerButton::Secondary);
        s.steps(3);
        shot(&mut s, &format!("14-menu-{end}"));

        for (name, size, scale) in [
            ("15-window-900x600", (900.0, 600.0), 1.0),
            ("16-900x600-at-150", (600.0, 400.0), 1.5),
            ("19-900x600-at-200", (450.0, 300.0), 2.0),
        ] {
            let mut s = setup(size, scale).open();
            draw(&mut s);
            s.h.state_mut().editor.set_save_state(SaveState::Saved);
            s.h.state_mut().editor.set_tool(Tool::Select);
            s.click_at(1150.0, 171.0);
            shot(&mut s, &format!("{name}-{end}"));
            // The shapes are too close together for that in the smallest one.
            if size.0 > 500.0 {
                s.click_at(800.0, 150.0);
                if size.0 < 900.0 {
                    s.click("Properties");
                }
                s.click("Blur");
                shot(&mut s, &format!("{name}-hide-{end}"));
            }
        }

        let mut s = normal().open();
        s.click("Text");
        s.click_at(1040.0, 330.0);
        shot(&mut s, &format!("17-text-start-{end}"));
        s.event(Event::PointerMoved(s.at(700.0, 300.0)));
        s.h.event_modifiers(Event::Zoom(2.0), Modifiers::COMMAND);
        s.event(Event::Text("Slow gauge".into()));
        s.steps(5);
        shot(&mut s, &format!("18-zoomed-{end}"));
        let _ = Vec2::ZERO;
    }
}
