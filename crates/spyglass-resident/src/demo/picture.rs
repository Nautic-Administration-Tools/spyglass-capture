//! A fictional desktop, drawn in code: two monitors with a harbour planner and a notes window.
use crate::{
    canvas::{Area, Canvas},
    text::{Fonts, Weight},
};
use spyglass_core::{Bitmap, Rect};
use spyglass_platform::{Frame, Monitor, WindowInfo};
use spyglass_ui_model::palette::{mix, Rgb};
use std::sync::OnceLock;

/// The left monitor has another scale and a negative origin, as on many desks.
const LEFT: Rect = Rect::new(-1200, 0, 1200, 900);
const MAIN: Rect = Rect::new(0, 0, 1920, 1080);
const ALL: Rect = Rect::new(-1200, 0, 3120, 1080);
const PLANNER: Rect = Rect::new(150, 190, 1010, 690);
const NOTES: Rect = Rect::new(1090, 330, 560, 520);
const MAP: Rect = Rect::new(-1090, 110, 940, 640);

pub fn monitors() -> Vec<Monitor> {
    vec![
        Monitor {
            id: "DEMO-1".into(),
            area: MAIN,
            scale: 1.25,
            primary: true,
        },
        Monitor {
            id: "DEMO-2".into(),
            area: LEFT,
            scale: 1.0,
            primary: false,
        },
    ]
}

pub fn windows() -> Vec<WindowInfo> {
    let window = |id, title: &str, app: &str, area| WindowInfo {
        covered: false,
        corner: 0,
        id,
        title: title.into(),
        app: app.into(),
        area,
    };
    vec![
        window(1, "Arrival notes", "notes.exe", NOTES),
        window(2, "Harbour planner: Port Marlin", "planner.exe", PLANNER),
        window(3, "Approach chart", "chart.exe", MAP),
    ]
}

pub fn frame() -> Frame {
    static IMAGE: OnceLock<Bitmap> = OnceLock::new();
    let draw = || {
        let fonts = Fonts::default();
        let mut c = Canvas::new(ALL.width as f32, ALL.height as f32, 1.0, &fonts);
        // Gaps between monitors are black, as in a real capture.
        c.fill(
            Area::new(0.0, 0.0, ALL.width as f32, ALL.height as f32),
            0.0,
            [0; 3],
        );
        desktop(&mut c);
        chart(&mut c, on_canvas(MAP));
        planner(&mut c, on_canvas(PLANNER));
        notes(&mut c, on_canvas(NOTES));
        Bitmap::from_rgba(ALL.width, ALL.height, c.pixmap.take()).expect("the size matches")
    };
    Frame {
        image: IMAGE.get_or_init(draw).clone(),
        area: ALL,
    }
}

fn on_canvas(r: Rect) -> Area {
    Area::new(
        (r.x - ALL.x) as f32,
        (r.y - ALL.y) as f32,
        r.width as f32,
        r.height as f32,
    )
}

const INK: Rgb = [38, 50, 66];
const SOFT: Rgb = [110, 122, 138];
const WHITE: Rgb = [255; 3];

fn text(c: &mut Canvas, x: f32, y: f32, words: &str, size: f32, color: Rgb) {
    c.text(words, x, y, size, Weight::Regular, color);
}
fn strong(c: &mut Canvas, x: f32, y: f32, words: &str, size: f32, color: Rgb) {
    c.text(words, x, y, size, Weight::Semibold, color);
}

fn desktop(c: &mut Canvas) {
    for (monitor, top, bottom) in [
        (MAIN, [44, 92, 128], [142, 184, 196]),
        (LEFT, [38, 78, 112], [120, 166, 184]),
    ] {
        let a = on_canvas(monitor);
        let bands = 120;
        for i in 0..bands {
            let (y, h) = (
                a.y + a.h * i as f32 / bands as f32,
                a.h / bands as f32 + 1.0,
            );
            let h = h.min(a.bottom() - y);
            c.fill(
                Area::new(a.x, y, a.w, h),
                0.0,
                mix(top, bottom, i as f32 / bands as f32),
            );
        }
        for (i, height) in [0.80, 0.86, 0.92].into_iter().enumerate() {
            let mut hill = vec![(a.right(), a.bottom()), (a.x, a.bottom())];
            for step in 0..=60 {
                let wave = (step as f32 * 0.36 + i as f32 * 1.7).sin() * 14.0;
                hill.push((a.x + a.w * step as f32 / 60.0, a.y + a.h * height + wave));
            }
            c.polygon(
                &hill,
                mix([90, 140, 160], [28, 70, 96], 0.4 + 0.3 * i as f32),
            );
        }
    }
    let bar = on_canvas(Rect::new(0, 1020, 1920, 60));
    c.fill(bar, 0.0, [232, 238, 243]);
    let colors = [
        [31, 122, 140],
        [224, 122, 95],
        [61, 90, 128],
        [129, 178, 154],
        [242, 204, 143],
        [109, 89, 122],
    ];
    for (i, color) in colors.into_iter().enumerate() {
        let x = bar.x + bar.w / 2.0 - 162.0 + 58.0 * i as f32;
        c.fill(Area::new(x, bar.middle() - 17.0, 34.0, 34.0), 8.0, color);
    }
    text(c, bar.right() - 90.0, bar.middle(), "09:42", 17.0, INK);
}

/// Window frame with a title. Returns the content area.
fn window(c: &mut Canvas, a: Area, title: &str) -> Area {
    for i in 0..8 {
        c.fill_alpha(a.shrink(-2.0 * i as f32), 12.0, [0; 3], 9);
    }
    c.fill(a, 8.0, WHITE);
    c.fill(Area::new(a.x, a.y, a.w, 42.0), 8.0, [236, 240, 244]);
    text(c, a.x + 18.0, a.y + 21.0, title, 16.0, INK);
    let x = a.right() - 24.0;
    let y = a.y + 21.0;
    c.polyline(&[(x - 5.0, y - 5.0), (x + 5.0, y + 5.0)], 1.5, SOFT);
    c.polyline(&[(x + 5.0, y - 5.0), (x - 5.0, y + 5.0)], 1.5, SOFT);
    c.outline(Area::new(x - 48.0, y - 5.0, 11.0, 11.0), 0.0, 1.5, SOFT);
    c.polyline(&[(x - 90.0, y), (x - 79.0, y)], 1.5, SOFT);
    c.outline(a, 8.0, 1.0, [176; 3]);
    Area::new(a.x + 1.0, a.y + 42.0, a.w - 2.0, a.h - 43.0)
}

fn planner(c: &mut Canvas, a: Area) {
    let page = window(c, a, "Harbour planner: Port Marlin");
    let (x, y) = (page.x + 28.0, page.y);
    strong(c, x, y + 36.0, "Berths today", 25.0, INK);
    text(c, x, y + 66.0, "Fictional data for the demo", 15.0, SOFT);
    let rows = [
        ("Berth", "Ship", "Arrives", "Status", None),
        ("4", "Silver Heron", "07:15", "Moored", Some([36, 122, 84])),
        (
            "7",
            "Northern Lark",
            "08:40",
            "Unloading",
            Some([40, 96, 170]),
        ),
        (
            "9",
            "Blue Marlin",
            "10:05",
            "On approach",
            Some([176, 98, 16]),
        ),
        ("12", "", "", "Free", Some([112, 122, 134])),
        (
            "14",
            "Copper Tern",
            "13:30",
            "Expected",
            Some([110, 72, 160]),
        ),
    ];
    for (i, (berth, ship, time, status, chip)) in rows.into_iter().enumerate() {
        let row = Area::new(x - 8.0, y + 96.0 + 46.0 * i as f32, page.w - 40.0, 46.0);
        if i % 2 == 0 {
            c.fill(row, 4.0, [243, 246, 249]);
        }
        let write = if i == 0 { strong } else { text };
        let ink = if i == 0 { SOFT } else { INK };
        for (words, at) in [(berth, 12.0), (ship, 130.0), (time, 430.0)] {
            write(c, x + at, row.middle(), words, 17.0, ink);
        }
        match chip {
            Some(color) => {
                let place = Area::new(x + 604.0, row.middle() - 14.0, 136.0, 28.0);
                c.fill(place, 14.0, color);
                c.text_centred(status, place, 15.0, Weight::Regular, WHITE);
            }
            None => write(c, x + 610.0, row.middle(), status, 17.0, ink),
        }
    }
    let base = page.bottom() - 34.0;
    strong(c, x, base - 184.0, "Ships per day", 18.0, INK);
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    for (i, (day, n)) in days
        .into_iter()
        .zip([5.0, 8.0, 6.0, 11.0, 9.0, 4.0, 7.0])
        .enumerate()
    {
        let left = x + 96.0 * i as f32;
        c.fill(
            Area::new(left, base - n * 13.0, 56.0, n * 13.0),
            3.0,
            [31, 122, 140],
        );
        let below = Area::new(left, base + 6.0, 56.0, 20.0);
        c.text_centred(day, below, 14.0, Weight::Regular, SOFT);
    }
}

fn notes(c: &mut Canvas, a: Area) {
    let page = window(c, a, "Arrival notes");
    c.fill(page, 0.0, [255, 252, 240]);
    let x = page.x + 30.0;
    strong(c, x, page.y + 40.0, "Blue Marlin", 24.0, INK);
    let lines = [
        "Berth 9, starboard side",
        "Pilot boards at 09:50",
        "Two tugs requested",
        "Shore power: 440 V",
        "",
        "Berth 12 is free until 18:00.",
        "Ask the harbour master first.",
    ];
    for (i, line) in lines.into_iter().enumerate() {
        text(c, x, page.y + 92.0 + 40.0 * i as f32, line, 18.0, INK);
    }
}

fn chart(c: &mut Canvas, a: Area) {
    let page = window(c, a, "Approach chart");
    c.fill(page, 0.0, [206, 228, 238]);
    for i in 1..12 {
        c.fill(
            Area::new(page.x + 78.0 * i as f32, page.y, 1.0, page.h),
            0.0,
            [170, 200, 214],
        );
    }
    for i in 1..8 {
        c.fill(
            Area::new(page.x, page.y + 76.0 * i as f32, page.w, 1.0),
            0.0,
            [170, 200, 214],
        );
    }
    let at = |points: &[(f32, f32)]| -> Vec<(f32, f32)> {
        points
            .iter()
            .map(|(x, y)| (page.x + x, page.y + y))
            .collect()
    };
    let sand = [238, 226, 190];
    c.polygon(
        &at(&[
            (0.0, 0.0),
            (330.0, 0.0),
            (290.0, 120.0),
            (160.0, 210.0),
            (0.0, 240.0),
        ]),
        sand,
    );
    let port = [
        (620.0, 597.0),
        (660.0, 440.0),
        (800.0, 360.0),
        (938.0, 340.0),
        (938.0, 597.0),
    ];
    c.polygon(&at(&port), sand);
    let route = [
        (120.0, 520.0),
        (330.0, 420.0),
        (520.0, 300.0),
        (610.0, 160.0),
        (820.0, 90.0),
    ];
    c.polyline(&at(&route), 3.0, [196, 54, 72]);
    for (x, y) in at(&route) {
        c.fill(Area::new(x - 7.0, y - 7.0, 14.0, 14.0), 7.0, [196, 54, 72]);
        c.fill(Area::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, WHITE);
    }
    text(c, page.x + 60.0, page.y + 80.0, "Cape Lantern", 18.0, INK);
    text(c, page.x + 740.0, page.y + 470.0, "Port Marlin", 18.0, INK);
}
