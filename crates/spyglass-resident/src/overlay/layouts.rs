//! Desks with several monitors, simulated: the overlay must fit every one of them.
use super::*;
use crate::{panel, pins};
use spyglass_core::Bitmap;
use spyglass_platform::{Frame, Monitor, WindowInfo};
use spyglass_ui_model::palette::LIGHT;

const NONE: ModifiersState = ModifiersState::empty();

/// x, y, width, height and percent. The first is the primary monitor.
type Desk = &'static [(i32, i32, u32, u32, u32)];

const DESKS: &[(&str, Desk)] = &[
    ("one", &[(0, 0, 1920, 1080, 100)]),
    (
        "small laptop and large screen on the left",
        &[(0, 0, 1366, 768, 125), (-2560, -400, 2560, 1440, 100)],
    ),
    (
        "primary on the right, laptop at 150% on the left",
        &[(0, 0, 1920, 1080, 100), (-1920, 280, 1920, 1200, 150)],
    ),
    (
        "portrait at 150% beside landscape at 200%",
        &[(0, 0, 2880, 1800, 200), (2880, -120, 1080, 1920, 150)],
    ),
    (
        "portrait at 200%",
        &[(0, 0, 1080, 1920, 200), (1080, 0, 1280, 720, 100)],
    ),
    (
        "one above the other with a gap at the side",
        &[(0, 0, 1920, 1080, 125), (300, -1024, 1280, 1024, 100)],
    ),
    (
        "three, touching at corners only",
        &[
            (0, 0, 1280, 800, 150),
            (1280, 800, 1024, 768, 100),
            (-1024, -768, 1024, 768, 175),
        ],
    ),
];

fn monitors(desk: Desk) -> Vec<Monitor> {
    let monitor = |(i, &(x, y, w, h, percent)): (usize, _)| Monitor {
        id: format!("DISPLAY{i}"),
        area: Rect::new(x, y, w, h),
        scale: percent as f32 / 100.0,
        primary: i == 0,
    };
    desk.iter().enumerate().map(monitor).collect()
}

fn desktop(monitors: &[Monitor]) -> Rect {
    let all = || monitors.iter().map(|m| m.area);
    let (x, y) = (all().map(|a| a.x).min(), all().map(|a| a.y).min());
    let right = all().map(|a| a.right()).max().unwrap();
    let bottom = all().map(|a| a.bottom()).max().unwrap();
    let (x, y) = (x.unwrap(), y.unwrap());
    Rect::new(x, y, right.abs_diff(x), bottom.abs_diff(y))
}

/// Every pixel tells where it is.
fn colour(x: i32, y: i32) -> [u8; 4] {
    [x as u8, y as u8, ((x >> 8) + (y >> 8) * 16) as u8, 255]
}

fn open(monitors: &[Monitor], mode: Mode) -> Overlay {
    let area = desktop(monitors);
    let mut image = Bitmap::new(area.width, area.height);
    let pixels = image.pixels_mut().as_chunks_mut().0;
    for (i, p) in pixels.iter_mut().enumerate() {
        let (x, y) = (i as u32 % area.width, i as u32 / area.width);
        *p = colour(area.x + x as i32, area.y + y as i32);
    }
    // One window lies on all monitors, as after an unplugged screen.
    let window = WindowInfo {
        id: 1,
        title: "Harbour planner with a long title that does not fit on a small screen".into(),
        area,
        ..WindowInfo::default()
    };
    let frozen = Frozen {
        frame: Frame { image, area },
        monitors: monitors.to_vec(),
        windows: vec![window],
    };
    let fonts = Fonts::default();
    Overlay::new(Arc::new(frozen), mode, Available::ALL, &LIGHT, fonts)
}

fn inside(what: &str, part: Rect, monitor: &Monitor) {
    let whole = Rect::new(0, 0, monitor.area.width, monitor.area.height);
    assert_eq!(
        part.intersect(&whole),
        Some(part),
        "{what}: {part:?} on {monitor:?}"
    );
}

/// The bar, its buttons, the magnifier and the size label, with the pointer in every corner.
#[test]
fn everything_on_the_overlay_stays_on_its_monitor() {
    for (name, desk) in DESKS {
        let monitors = monitors(desk);
        let mut o = open(&monitors, Mode::Region);
        for (i, m) in monitors.iter().enumerate() {
            let (w, h) = (f64::from(m.area.width), f64::from(m.area.height));
            for (x, y) in [
                (0.0, 0.0),
                (w - 1.0, 0.0),
                (0.0, h - 1.0),
                (w - 1.0, h - 1.0),
                (w / 2.0, h / 2.0),
            ] {
                o.pointer(i, x, y);
                o.update(i);
                let scene = &o.views[i].scene;
                let bar = o.bar.as_ref().unwrap();
                assert_eq!(bar.monitor, i);
                inside(&format!("bar, {name}"), bar.area, m);
                for c in &bar.controls {
                    let px = |v: f32| (v * m.scale).round() as i32;
                    let a = c.area;
                    let size = (px(a.w) as u32, px(a.h) as u32);
                    let area = Rect::new(px(a.x), px(a.y), size.0, size.1);
                    inside(&format!("{}, {name}", c.name), area, m);
                    assert_eq!(
                        bar.hit(area.x + 3, area.y + 3)
                            .map(|i| &bar.controls[i].name),
                        Some(&c.name)
                    );
                }
                inside(
                    &format!("label, {name}"),
                    scene.label.as_ref().unwrap().1.area(),
                    m,
                );
                if let Some((_, lens)) = &scene.lens {
                    inside(&format!("magnifier, {name}"), lens.area(), m);
                }
            }
        }
    }
}

/// From any monitor to any other. The mouse stays with the window where it was pressed, so its
/// position lies outside that window.
#[test]
fn a_drag_across_monitors_takes_exactly_these_pixels() {
    for (name, desk) in DESKS {
        let monitors = monitors(desk);
        for (i, from) in monitors.iter().enumerate() {
            for (k, to) in monitors.iter().enumerate() {
                let mut o = open(&monitors, Mode::Region);
                let start = (from.area.x + 200, from.area.y + 300);
                let end = (to.area.right() - 40, to.area.bottom() - 30);
                let local =
                    |(x, y): (i32, i32)| (f64::from(x - from.area.x), f64::from(y - from.area.y));
                o.pointer(i, local(start).0, local(start).1);
                o.press(true, NONE);
                o.pointer(i, local(end).0, local(end).1);
                for m in 0..monitors.len() {
                    o.update(m);
                    assert_eq!(
                        o.views[m].scene.lens.is_some(),
                        m == k,
                        "{name}: one magnifier, where the pointer is"
                    );
                }
                let Outcome::Finished(choice) = o.press(false, NONE) else {
                    panic!("not finished");
                };
                let expected = Rect::new(
                    start.0.min(end.0),
                    start.1.min(end.1),
                    start.0.abs_diff(end.0) + 1,
                    start.1.abs_diff(end.1) + 1,
                );
                assert_eq!(choice.area, expected, "{name} from {i} to {k}");
                let capture = spyglass_ui_model::flow::work::cut(1, &o.frozen, choice).unwrap();
                let image = capture.image.unwrap();
                assert_eq!(image.pixel(0, 0), Some(colour(expected.x, expected.y)));
                assert_eq!(
                    image.pixel(image.width() - 1, image.height() - 1),
                    Some(colour(expected.right() - 1, expected.bottom() - 1))
                );
            }
        }
    }
}

/// Each window must show its own part of the frozen desktop.
#[test]
fn every_window_shows_its_own_monitor() {
    for (name, desk) in DESKS {
        let monitors = monitors(desk);
        let o = open(&monitors, Mode::Region);
        for (i, m) in monitors.iter().enumerate() {
            let (width, height) = (m.area.width, m.area.height);
            let mut pixels = vec![0; (width * height) as usize];
            let mut target = Target {
                pixels: &mut pixels,
                width,
                height,
            };
            // As in a bright selection, so the colours are exact.
            let whole = target.bounds();
            let origin = o.frozen.frame.area;
            let corner = (m.area.x - origin.x, m.area.y - origin.y);
            target.picture(&o.frozen.frame.image, corner, Some(whole), whole);
            for (x, y) in [
                (0, 0),
                (width - 1, 0),
                (0, height - 1),
                (width - 1, height - 1),
            ] {
                let [r, g, b, _] = colour(m.area.x + x as i32, m.area.y + y as i32);
                let shown = pixels[(y * width + x) as usize];
                assert_eq!(
                    shown,
                    u32::from_be_bytes([0, r, g, b]),
                    "{name}, monitor {i}, {x} {y}"
                );
            }
        }
    }
}

#[test]
fn a_full_screen_choice_gives_the_monitor_under_the_pointer() {
    for (name, desk) in DESKS {
        let monitors = monitors(desk);
        for (i, m) in monitors.iter().enumerate().filter(|_| monitors.len() > 1) {
            let mut o = open(&monitors, Mode::FullScreen);
            o.pointer(i, 5.0, f64::from(m.area.height) - 5.0);
            o.press(true, NONE);
            let Outcome::Finished(choice) = o.press(false, NONE) else {
                panic!("{name}: not finished");
            };
            assert_eq!(choice.area, m.area, "{name}");
        }
    }
}

#[test]
fn the_panel_and_pins_stay_on_their_monitor() {
    for (name, desk) in DESKS {
        for m in monitors(desk) {
            let size = |points: f32| (points * m.scale).round() as u32;
            // The panel is 376 points wide and at most about 230 high with a long message.
            let place = panel::place(&m, None, size(376.0), size(230.0));
            assert_eq!(place.intersect(&m.area), Some(place), "panel, {name}");
            for count in 0..20 {
                let place = pins::place(&m, count, (m.area.width * 3 / 5, m.area.height * 3 / 5));
                assert_eq!(place.intersect(&m.area), Some(place), "pin {count}, {name}");
            }
        }
    }
}

#[test]
fn a_pin_from_a_monitor_that_is_gone_comes_back() {
    let all = monitors(DESKS[1].1);
    let (main, left) = (&all[..1], all[1].area);
    let pin = Rect::new(left.x + 100, left.y + 50, 400, 300);
    assert_eq!(pins::back_on_screen(pin, &all), None);
    let back = pins::back_on_screen(pin, main).unwrap();
    assert_eq!(back.intersect(&main[0].area), Some(back));
    // Enough of it is visible to take hold of.
    let edge = Rect::new(1300, 700, 400, 300);
    assert_eq!(pins::back_on_screen(edge, main), None);
    assert_eq!(pins::back_on_screen(pin, &[]), None);
}
