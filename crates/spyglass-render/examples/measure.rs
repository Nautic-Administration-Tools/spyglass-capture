//! Times the work that a user waits for. `cargo run --release --example measure`
use spyglass_core::{
    document::{Annotation, Cover, Document, Shape, Style},
    Bitmap, Point, Rect,
};
use spyglass_render::{
    decode, edit, encode, measure_text, prepare_fonts, prepare_fonts_early, render, Format, Preview,
};
use std::time::Instant;

const W: u32 = 3840;
const H: u32 = 2160;

/// Flat areas, text-like detail and one photo-like area, as in a normal desktop.
fn desktop() -> Bitmap {
    let mut b = Bitmap::new(W, H);
    for (i, px) in b.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % W, i as u32 / W);
        let mut v = if x < 600 {
            [228, 235, 241]
        } else {
            [250, 251, 253]
        };
        if y % 28 < 14 && ((x * 7919) ^ ((y / 28) * 104_729)) % 5 == 0 && x % 900 < 700 {
            v = [40 + (x % 90) as u8, 50 + (y % 60) as u8, 70];
        }
        if x > 2600 && y > 1200 {
            let n = (i as u32).wrapping_mul(2_654_435_761) >> 29;
            v = [(x / 16) as u8, (y / 9) as u8, ((x + y) / 24 + n) as u8];
        }
        px.copy_from_slice(&[v[0], v[1], v[2], 255]);
    }
    b
}

fn twenty() -> Document {
    let p = |x, y| Point { x, y };
    let mut doc = Document::default();
    for i in 0..20u32 {
        let (x, y) = (
            200.0 + (i % 5) as f32 * 700.0,
            150.0 + (i / 5) as f32 * 500.0,
        );
        let area = Rect::new(x as i32, y as i32, 420, 260);
        let shape = match i % 10 {
            0 => Shape::Arrow {
                from: p(x, y),
                to: p(x + 500.0, y + 300.0),
            },
            1 => Shape::Box {
                area,
                filled: false,
            },
            2 => Shape::Text {
                at: p(x, y),
                text: "Check this value\nbefore Friday".into(),
                size: 48.0,
            },
            3 => Shape::Step {
                at: p(x, y),
                number: i,
                radius: 40.0,
            },
            4 => Shape::Highlight { area },
            5 => Shape::Redact {
                area,
                cover: Cover::Solid,
            },
            6 => Shape::Ellipse {
                area,
                filled: false,
            },
            7 => Shape::Pen {
                points: (0..400)
                    .map(|k| p(x + k as f32, y + (k as f32 / 20.0).sin() * 80.0))
                    .collect(),
            },
            8 => Shape::Redact {
                area,
                cover: Cover::Blur,
            },
            _ => Shape::Line {
                from: p(x, y),
                to: p(x + 500.0, y + 200.0),
            },
        };
        doc.annotations.push(Annotation {
            id: i as u64,
            shape,
            style: Style {
                width: 8.0,
                ..Style::default()
            },
        });
    }
    doc
}

fn time(name: &str, runs: usize, mut work: impl FnMut()) {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!(
        "{name:<46} median {:>7.1} ms   worst {:>7.1} ms",
        times[runs / 2],
        times[runs - 1]
    );
}

fn main() {
    // The start of the editor: the search runs on its own thread, and the user adds a text.
    prepare_fonts_early();
    time("first text while the fonts load", 1, || {
        measure_text("Check this value", 48.0);
    });
    time("load system fonts (once)", 1, prepare_fonts);
    let (base, doc) = (desktop(), twenty());
    time("render 3840x2160, 20 annotations", 15, || {
        drop(render(&base, &doc))
    });
    time("copy of the image alone", 15, || {
        drop(std::hint::black_box(base.clone()))
    });
    time("open preview at 1920x1080", 9, || {
        drop(Preview::new(&base, &doc, 1920, 1080))
    });
    for (label, max) in [("4K", 9999), ("1920x1080", 1920)] {
        let mut view = Preview::new(&base, &doc, max, max);
        for (what, index) in [("arrow", 0), ("text", 2), ("solid cover", 5), ("blur", 8)] {
            let mut now = doc.clone();
            let mut step = 0.0;
            time(&format!("drag {what}, preview {label}"), 60, || {
                step += 5.0;
                now.annotations[index] = edit::moved(&doc.annotations[index], step, step * 0.6);
                view.update(&base, &now);
            });
            view.update(&base, &doc);
        }
        // The worst case: a thin shape from corner to corner, with and without other shapes.
        for count in [1, 20] {
            let mut long = doc.clone();
            long.annotations.truncate(count);
            let mut step = 0.0;
            let name = format!("drag corner to corner, {count} shapes, {label}");
            time(&name, 60, || {
                step += 5.0;
                let to = Point {
                    x: 3700.0 - step,
                    y: 2050.0,
                };
                long.annotations[0].shape = Shape::Arrow {
                    from: Point { x: 60.0, y: 60.0 },
                    to,
                };
                view.update(&base, &long);
            });
        }
    }
    let done = render(&base, &doc);
    for format in [
        Format::PngFast,
        Format::PngSmall,
        Format::Jpeg { quality: 90 },
        Format::WebP,
    ] {
        let mut size = 0;
        time(&format!("encode {format:?}"), 3, || {
            size = encode(&done, format).map_or(0, |b| b.len())
        });
        println!("{:<46} {:.2} MB", "", size as f64 / 1e6);
        let file = encode(&done, format).expect("a picture");
        time(&format!("decode {format:?}"), 9, || drop(decode(&file)));
    }
}
