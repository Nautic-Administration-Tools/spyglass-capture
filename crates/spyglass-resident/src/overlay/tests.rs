use super::*;
use crate::demo;
use spyglass_ui_model::palette::{DARK, LIGHT};

const NONE: ModifiersState = ModifiersState::empty();

fn overlay(mode: Mode) -> Overlay {
    Overlay::new(
        demo::frozen(),
        mode,
        Available::ALL,
        &LIGHT,
        Fonts::default(),
    )
}

struct Window {
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

impl Window {
    fn new(o: &Overlay, monitor: usize) -> Self {
        let a = o.area(monitor);
        Self {
            pixels: vec![0xABCDEF; (a.width * a.height) as usize],
            width: a.width,
            height: a.height,
        }
    }
    /// Paints only what changed and returns how many pixels that were.
    fn follow(&mut self, o: &mut Overlay, monitor: usize) -> u64 {
        let changed = o.update(monitor);
        let mut t = Target {
            pixels: &mut self.pixels,
            width: self.width,
            height: self.height,
        };
        changed
            .iter()
            .for_each(|clip| o.paint(monitor, &mut t, *clip));
        changed
            .iter()
            .map(|r| u64::from(r.width) * u64::from(r.height))
            .sum()
    }
    fn assert_complete(&mut self, o: &Overlay, monitor: usize, what: &str) {
        let mut full = vec![0; self.pixels.len()];
        let mut t = Target {
            pixels: &mut full,
            width: self.width,
            height: self.height,
        };
        let whole = t.bounds();
        o.paint(monitor, &mut t, whole);
        let wrong = full.iter().zip(&self.pixels).position(|(a, b)| a != b);
        let at = wrong.map(|i| (i as u32 % self.width, i as u32 / self.width));
        assert_eq!(at, None, "stale pixel after {what}");
    }
}

fn press(o: &mut Overlay, name: NamedKey, modifiers: ModifiersState) -> Outcome {
    o.key(&Key::Named(name), true, false, modifiers)
}

/// The important one: painting only the changed parts must give the same picture as painting all.
#[test]
fn partial_painting_leaves_no_stale_pixels() {
    let mut o = overlay(Mode::Region);
    let mut windows = [Window::new(&o, 0), Window::new(&o, 1)];
    type Step = (&'static str, fn(&mut Overlay));
    let steps: &[Step] = &[
        ("opening", |_| {}),
        ("a window", |o| drop(o.pointer(0, 700.0, 520.0))),
        ("a neighbour window", |o| drop(o.pointer(0, 1300.0, 600.0))),
        ("the bar", |o| drop(o.pointer(0, 960.0, 50.0))),
        ("the desktop", |o| drop(o.pointer(0, 1800.0, 1000.0))),
        ("the other monitor", |o| drop(o.pointer(1, 400.0, 400.0))),
        ("back", |o| drop(o.pointer(0, 300.0, 300.0))),
        ("pressing", |o| drop(o.press(true, NONE))),
        ("dragging", |o| drop(o.pointer(0, 900.0, 700.0))),
        ("a little further", |o| drop(o.pointer(0, 905.0, 698.0))),
        ("across the start", |o| drop(o.pointer(0, 100.0, 90.0))),
        ("onto the other monitor", |o| {
            drop(o.pointer(0, -300.0, 200.0))
        }),
        ("letting go", |o| {
            drop(o.press(false, ModifiersState::CONTROL))
        }),
        ("an arrow key", |o| {
            drop(press(o, NamedKey::ArrowRight, NONE))
        }),
        ("a large resize", |o| {
            drop(press(
                o,
                NamedKey::ArrowDown,
                ModifiersState::CONTROL | ModifiersState::SHIFT,
            ))
        }),
        ("tab", |o| drop(press(o, NamedKey::Tab, NONE))),
        ("another mode", |o| drop(o.set_mode(Mode::Window))),
        ("full screen", |o| drop(o.set_mode(Mode::FullScreen))),
    ];
    for (what, step) in steps {
        step(&mut o);
        for (i, w) in windows.iter_mut().enumerate() {
            w.follow(&mut o, i);
            w.assert_complete(&o, i, what);
        }
    }
}

#[test]
fn moving_the_mouse_paints_little_and_a_still_mouse_paints_nothing() {
    let mut o = overlay(Mode::Region);
    let mut w = Window::new(&o, 0);
    o.pointer(0, 300.0, 300.0);
    w.follow(&mut o, 0);
    o.press(true, NONE);
    o.pointer(0, 900.0, 700.0);
    w.follow(&mut o, 0);
    o.pointer(0, 904.0, 702.0);
    let painted = w.follow(&mut o, 0);
    let all = u64::from(w.width) * u64::from(w.height);
    assert!(painted > 0 && painted < all / 10, "{painted} of {all}");
    o.pointer(0, 904.0, 702.0);
    assert_eq!(w.follow(&mut o, 0), 0);
}

#[test]
fn every_mode_is_one_click_or_key_away() {
    for (key, mode) in [
        ("w", Mode::Window),
        ("T", Mode::Text),
        ("f", Mode::FullScreen),
        ("r", Mode::Region),
    ] {
        let mut o = overlay(Mode::Region);
        o.key(&Key::Character(key.into()), true, false, NONE);
        assert_eq!(o.selector.mode(), mode);
    }
    for name in [
        "Capture a window",
        "Capture the full screen",
        "Copy text from screen",
    ] {
        let mut o = overlay(Mode::Region);
        o.update(0);
        let (controls, _) = o.controls(0);
        let c = controls
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(c.selected, Some(false));
        let (x, y) = ((c.area.x + 5.0) * 1.25, (c.area.y + 5.0) * 1.25);
        o.pointer(0, x.into(), y.into());
        o.press(true, NONE);
        o.press(false, NONE);
        o.update(0);
        assert_eq!(
            o.controls(0)
                .0
                .iter()
                .find(|c| c.selected == Some(true))
                .unwrap()
                .name,
            name
        );
    }
}

#[test]
fn a_click_on_the_bar_never_selects_what_lies_below() {
    let mut o = overlay(Mode::Region);
    o.update(0);
    let bar = o.bar.as_ref().unwrap().area;
    o.pointer(0, f64::from(bar.x + 3), f64::from(bar.y + 3));
    assert_eq!(o.press(true, NONE), Outcome::Continue);
    assert_eq!(o.press(false, NONE), Outcome::Continue);
    assert!(!o.selector.is_dragging());
}

#[test]
fn a_drag_gives_the_exact_pixels_on_a_scaled_monitor() {
    let mut o = overlay(Mode::Region);
    o.pointer(0, 160.0, 320.0);
    o.press(true, NONE);
    o.pointer(0, 936.4, 652.9);
    let Outcome::Finished(choice) = o.press(false, NONE) else {
        panic!("not finished")
    };
    assert_eq!(choice.area, Rect::new(160, 320, 777, 333));
    // The second monitor has its origin at -1200.
    let mut o = overlay(Mode::Region);
    o.pointer(1, 10.0, 10.0);
    o.press(true, NONE);
    o.pointer(1, 59.0, 39.0);
    let Outcome::Finished(choice) = o.press(false, NONE) else {
        panic!("not finished")
    };
    assert_eq!(choice.area, Rect::new(-1190, 10, 50, 30));
}

#[test]
fn the_keyboard_reaches_every_button() {
    let mut o = overlay(Mode::Region);
    o.update(0);
    let count = o.controls(0).0.len();
    for _ in 0..count {
        press(&mut o, NamedKey::Tab, NONE);
    }
    assert_eq!(o.controls(0).0[o.controls(0).1.unwrap()].name, "Cancel");
    assert_eq!(press(&mut o, NamedKey::Enter, NONE), Outcome::Cancelled);
    assert_eq!(
        press(&mut overlay(Mode::Text), NamedKey::Escape, NONE),
        Outcome::Cancelled
    );
}

#[test]
fn adjusting_offers_a_button_to_finish() {
    let mut o = Overlay::new(
        demo::frozen(),
        Mode::Region,
        Available::ALL,
        &DARK,
        Fonts::default(),
    );
    press(&mut o, NamedKey::ArrowRight, NONE);
    o.update(0);
    let i = o
        .controls(0)
        .0
        .iter()
        .position(|c| c.name == "Capture")
        .unwrap();
    assert!(matches!(o.activate(i), Outcome::Finished(_)));
}

#[test]
fn modes_without_their_part_are_not_offered() {
    let available = Available {
        screen_capture: true,
        ..Available::default()
    };
    let mut o = Overlay::new(
        demo::frozen(),
        Mode::Region,
        available,
        &LIGHT,
        Fonts::default(),
    );
    o.update(0);
    let names: Vec<_> = o.controls(0).0.iter().map(|c| c.name.clone()).collect();
    assert_eq!(
        names,
        [
            "Capture an area",
            "Capture the full screen",
            "Capture the last area again",
            "Capture all screens",
            "Capture after a delay",
            "Help",
            "Cancel"
        ]
    );
}
