//! Time per frame while dragging on a 4K picture. Run it with optimised crates:
//! `cargo test -p spyglass-editor --release --test speed -- --ignored --nocapture`
mod common;
use common::Setup;
use egui::{Event, Key, Modifiers, PointerButton, Vec2};
use spyglass_core::Bitmap;
use std::time::{Duration, Instant};

#[test]
#[ignore = "a measurement"]
fn dragging_on_a_4k_picture() {
    for (tool, zoomed) in [
        (Key::A, false),
        (Key::A, true),
        (Key::P, false),
        (Key::X, false),
        (Key::X, true),
    ] {
        let mut picture = Bitmap::new(3840, 2160);
        for (i, v) in picture.pixels_mut().iter_mut().enumerate() {
            *v = if i % 4 == 3 { 255 } else { (i / 97) as u8 };
        }
        let mut s = Setup {
            size: Vec2::new(1920.0, 1040.0),
            picture,
            ..Setup::default()
        }
        .open();
        if zoomed {
            s.key(Modifiers::COMMAND, Key::Num1);
            s.settle();
        }
        s.key(Modifiers::NONE, tool);
        let mut times: Vec<Duration> = Vec::new();
        let from = egui::pos2(300.0, 300.0);
        s.event(Event::PointerMoved(from));
        s.event(Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        for i in 0..120 {
            let to = from + Vec2::new(i as f32 * 10.0, i as f32 * 5.0);
            s.h.event(Event::PointerMoved(to));
            let start = Instant::now();
            s.steps(1);
            times.push(start.elapsed());
        }
        times.sort();
        println!(
            "{tool:?} zoomed: {zoomed}, half within {:.1?}, 95% within {:.1?}, longest {:.1?}",
            times[60], times[114], times[119]
        );
    }
}
