//! Draws every shape over a fictional screenshot. `cargo run --example sheet -- out.png`
use spyglass_core::{
    document::{Annotation, Color, Cover, Document, Shape, Style},
    job::JobContext,
    registry::{Registry, Values},
    Bitmap, Point, Rect,
};
use spyglass_render::{encode, render, Format};

const NAVY: Color = [22, 37, 61, 255];
const TEAL: Color = [13, 138, 138, 255];
const RED: Color = [226, 48, 62, 255];
const YELLOW: Color = [255, 221, 51, 255];
const BLUE: Color = [37, 99, 235, 255];
const BLACK: Color = [17, 24, 39, 255];

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn fill(b: &mut Bitmap, r: Rect, c: Color) {
    let w = b.width();
    for y in r.y.max(0) as u32..(r.bottom().max(0) as u32).min(b.height()) {
        for x in r.x.max(0) as u32..(r.right().max(0) as u32).min(w) {
            let i = (y as usize * w as usize + x as usize) * 4;
            b.pixels_mut()[i..i + 4].copy_from_slice(&c);
        }
    }
}

#[derive(Default)]
struct List(Document);

impl List {
    fn add(&mut self, shape: Shape, color: Color, width: f32) -> &mut Self {
        self.0.next_id += 1;
        let id = self.0.next_id;
        self.0.annotations.push(Annotation {
            id,
            shape,
            style: Style { color, width },
        });
        self
    }
    fn text(&mut self, x: f32, y: f32, text: &str, size: f32, color: Color) -> &mut Self {
        self.add(
            Shape::Text {
                at: p(x, y),
                text: text.into(),
                size,
            },
            color,
            1.0,
        )
    }
}

/// A made-up berth planner: a light half and a dark half.
fn screenshot() -> Bitmap {
    let mut b = Bitmap::new(1400, 900);
    fill(&mut b, Rect::new(0, 0, 1400, 900), [244, 247, 250, 255]);
    fill(&mut b, Rect::new(0, 0, 1400, 52), NAVY);
    fill(&mut b, Rect::new(0, 52, 180, 848), [228, 235, 241, 255]);
    fill(&mut b, Rect::new(0, 108, 180, 36), [200, 226, 226, 255]);
    for row in 0..9 {
        let y = 130 + row * 40;
        let shade = if row % 2 == 0 {
            [255; 4]
        } else {
            [237, 242, 246, 255]
        };
        fill(&mut b, Rect::new(200, y, 760, 40), shade);
    }
    fill(&mut b, Rect::new(990, 80, 390, 410), [27, 34, 48, 255]);
    fill(&mut b, Rect::new(200, 520, 1180, 350), [255; 4]);
    for (i, h) in [120, 180, 90, 210, 160, 240, 130].into_iter().enumerate() {
        fill(
            &mut b,
            Rect::new(240 + i as i32 * 58, 840 - h, 38, h as u32),
            [150, 196, 200, 255],
        );
    }
    let mut words = List::default();
    let grey = [82, 96, 117, 255];
    words.text(
        20.0,
        13.0,
        "Fictional Harbour - Berth planner",
        19.0,
        [255; 4],
    );
    for (i, s) in [
        "Overview", "Arrivals", "Berths", "Tides", "Crew", "Invoices",
    ]
    .iter()
    .enumerate()
    {
        words.text(24.0, 76.0 + i as f32 * 40.0, s, 15.0, NAVY);
    }
    words.text(200.0, 88.0, "Expected arrivals", 21.0, NAVY);
    let ships = [
        "Sea Lantern",
        "Blue Heron",
        "Morning Tide",
        "Little Auk",
        "Copper Bay",
        "North Pier",
        "Silver Eel",
        "Quiet Water",
        "Old Compass",
    ];
    for (i, ship) in ships.iter().enumerate() {
        let y = 140.0 + i as f32 * 40.0;
        words.text(216.0, y, ship, 15.0, NAVY);
        words.text(420.0, y, &format!("Berth {}", i + 3), 15.0, grey);
        words.text(
            560.0,
            y,
            &format!("{:02}:{:02}", 7 + i, i * 7 % 60),
            15.0,
            grey,
        );
        words.text(
            700.0,
            y,
            &format!("harbour-{}@example.test", 1041 + i * 37),
            15.0,
            grey,
        );
    }
    let log = [
        "$ berth status --all",
        "berth 3  free    draught 7.2 m",
        "berth 4  busy    leaves 14:20",
        "berth 5  free    draught 5.9 m",
        "warning: tide gauge 2 is slow",
        "berth 6  busy    leaves 16:05",
    ];
    for (i, line) in log.iter().enumerate() {
        words.text(
            1010.0,
            96.0 + i as f32 * 28.0,
            line,
            15.0,
            [205, 214, 228, 255],
        );
    }
    words.text(240.0, 540.0, "Arrivals per day", 17.0, NAVY);
    // Screen text has no contrast edge: draw it on a background of nearly the same colour.
    render(&b, &words.0)
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "render-sheet.png".into());
    let mut l = List::default();
    let boxed = |x, y, w, h| Rect::new(x, y, w, h);
    // Light table: marker, box, arrow, steps and covers.
    l.add(
        Shape::Highlight {
            area: boxed(208, 174, 300, 32),
        },
        YELLOW,
        1.0,
    );
    l.add(
        Shape::Box {
            area: boxed(404, 212, 230, 36),
            filled: false,
        },
        RED,
        4.0,
    );
    l.add(
        Shape::Arrow {
            from: p(310.0, 404.0),
            to: p(400.0, 254.0),
        },
        RED,
        4.0,
    );
    l.text(270.0, 405.0, "Wrong berth?\nPlease check", 22.0, RED);
    l.add(
        Shape::Redact {
            area: boxed(692, 134, 230, 32),
            cover: Cover::Solid,
        },
        BLACK,
        1.0,
    );
    l.add(
        Shape::Redact {
            area: boxed(692, 174, 230, 32),
            cover: Cover::Pixelate,
        },
        BLACK,
        1.0,
    );
    l.add(
        Shape::Redact {
            area: boxed(692, 214, 230, 32),
            cover: Cover::Blur,
        },
        BLACK,
        1.0,
    );
    for (i, c) in [RED, TEAL, BLUE, YELLOW].into_iter().enumerate() {
        let number = [1, 2, 12, 345][i];
        l.add(
            Shape::Step {
                at: p(500.0 + i as f32 * 46.0, 350.0),
                number,
                radius: 17.0,
            },
            c,
            1.0,
        );
    }
    l.add(
        Shape::Step {
            at: p(720.0, 350.0),
            number: 7,
            radius: 32.0,
        },
        TEAL,
        1.0,
    );
    // Dark panel.
    l.add(
        Shape::Highlight {
            area: boxed(1004, 206, 250, 28),
        },
        YELLOW,
        1.0,
    );
    l.add(
        Shape::Arrow {
            from: p(1290.0, 330.0),
            to: p(1200.0, 240.0),
        },
        YELLOW,
        6.0,
    );
    l.add(
        Shape::Ellipse {
            area: boxed(1090, 112, 90, 40),
            filled: false,
        },
        RED,
        3.0,
    );
    l.text(1060.0, 330.0, "This gauge is slow", 24.0, YELLOW);
    l.add(
        Shape::Line {
            from: p(1010.0, 400.0),
            to: p(1200.0, 400.0),
        },
        TEAL,
        5.0,
    );
    l.text(1010.0, 420.0, "Teal on dark 😀", 26.0, TEAL);
    // White panel: every size of arrow, filled shapes, pen, see-through colours.
    for (i, w) in [2.0, 4.0, 8.0, 14.0].into_iter().enumerate() {
        let y = 560.0 + i as f32 * 48.0;
        l.add(
            Shape::Arrow {
                from: p(700.0, y + 20.0),
                to: p(900.0, y),
            },
            [RED, BLUE, TEAL, NAVY][i],
            w,
        );
    }
    l.add(
        Shape::Arrow {
            from: p(700.0, 790.0),
            to: p(722.0, 780.0),
        },
        RED,
        6.0,
    );
    l.add(
        Shape::Arrow {
            from: p(760.0, 800.0),
            to: p(860.0, 775.0),
        },
        [226, 48, 62, 120],
        10.0,
    );
    l.add(
        Shape::Box {
            area: boxed(950, 545, 110, 70),
            filled: true,
        },
        TEAL,
        4.0,
    );
    l.add(
        Shape::Box {
            area: boxed(950, 640, 110, 70),
            filled: false,
        },
        BLUE,
        2.0,
    );
    l.add(
        Shape::Box {
            area: boxed(950, 740, 110, 70),
            filled: true,
        },
        [37, 99, 235, 90],
        4.0,
    );
    l.add(
        Shape::Ellipse {
            area: boxed(1090, 545, 110, 70),
            filled: true,
        },
        YELLOW,
        4.0,
    );
    l.add(
        Shape::Ellipse {
            area: boxed(1090, 640, 110, 70),
            filled: false,
        },
        RED,
        5.0,
    );
    let wave = (0..90).map(|i| {
        let t = i as f32 / 89.0;
        p(
            1230.0 + t * 130.0,
            590.0 + (t * 18.0).sin() * 30.0 * (1.0 - t * 0.5),
        )
    });
    l.add(
        Shape::Pen {
            points: wave.collect(),
        },
        BLUE,
        4.0,
    );
    let rough = [
        (1230., 680.),
        (1250., 660.),
        (1262., 690.),
        (1290., 655.),
        (1300., 700.),
        (1350., 670.),
    ];
    l.add(
        Shape::Pen {
            points: rough.iter().map(|q| p(q.0, q.1)).collect(),
        },
        RED,
        7.0,
    );
    l.text(1090.0, 740.0, "Navy text", 30.0, NAVY);
    l.text(1090.0, 785.0, "White text", 30.0, [255; 4]);
    l.text(1250.0, 745.0, "small label", 14.0, RED);
    l.add(
        Shape::Arrow {
            from: p(1330.0, 840.0),
            to: p(1420.0, 760.0),
        },
        RED,
        5.0,
    );
    let mut sheet = render(&screenshot(), &l.0);

    // The effects, each on a small part, below each other at the left.
    let mut registry = Registry::default();
    spyglass_render::register_builtin(&mut registry).expect("effects");
    let mini = screenshot()
        .crop(Rect::new(200, 80, 212, 120))
        .expect("inside");
    let mut out = Bitmap::new(sheet.width(), sheet.height() + 220);
    let split = sheet.pixels().len();
    out.pixels_mut()[..split].copy_from_slice(sheet.pixels());
    fill(&mut out, Rect::new(0, 900, 1400, 220), [226, 232, 238, 255]);
    sheet = out;
    let mut x = 6;
    for effect in registry.effects() {
        let done = effect
            .apply(&mini, &Values::new(), &JobContext::default())
            .expect("effect");
        paste(&mut sheet, &done, x, 920);
        x += done.width() + 4;
    }
    let bytes = encode(&sheet, Format::PngSmall).expect("encode");
    std::fs::write(&path, bytes).expect("write");
    println!("{path}");
}

fn paste(to: &mut Bitmap, from: &Bitmap, x: u32, y: u32) {
    for fy in 0..from.height() {
        for fx in 0..from.width() {
            let (Some(s), Some(d)) = (from.pixel(fx, fy), to.pixel(x + fx, y + fy)) else {
                continue;
            };
            let a = s[3] as u32;
            let i = ((y + fy) as usize * to.width() as usize + (x + fx) as usize) * 4;
            for c in 0..3 {
                to.pixels_mut()[i + c] = ((s[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
}
