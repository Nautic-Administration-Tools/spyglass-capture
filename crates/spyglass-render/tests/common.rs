//! Helpers for the tests. Not a test itself.
#![allow(dead_code)]
use spyglass_core::{
    document::{Annotation, Color, Document, Shape, Style},
    Bitmap, Point, Rect,
};

pub const RED: Color = [226, 48, 62, 255];
pub const WHITE: Color = [255; 4];

pub fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

pub fn flat(width: u32, height: u32, color: Color) -> Bitmap {
    let pixels = color.repeat(width as usize * height as usize);
    Bitmap::from_rgba(width, height, pixels).unwrap()
}

/// Different in every pixel, and different for every seed. Opaque.
pub fn noise(width: u32, height: u32, seed: u32) -> Bitmap {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    let mut out = flat(width, height, WHITE);
    for px in out.pixels_mut().as_chunks_mut::<4>().0.iter_mut() {
        for c in &mut px[..3] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *c = state as u8;
        }
    }
    out
}

pub fn document(shapes: impl IntoIterator<Item = Shape>) -> Document {
    let mut doc = Document::default();
    for shape in shapes {
        doc.next_id += 1;
        doc.annotations.push(Annotation {
            id: doc.next_id,
            shape,
            style: Style::default(),
        });
    }
    doc
}

/// One of each shape, all inside 300 x 200.
pub fn every_shape() -> Vec<Shape> {
    use spyglass_core::document::Cover::*;
    vec![
        Shape::Arrow {
            from: p(20.0, 20.0),
            to: p(90.0, 60.0),
        },
        Shape::Line {
            from: p(100.0, 20.0),
            to: p(160.0, 50.0),
        },
        Shape::Box {
            area: Rect::new(170, 20, 50, 40),
            filled: false,
        },
        Shape::Box {
            area: Rect::new(230, 20, 50, 40),
            filled: true,
        },
        Shape::Ellipse {
            area: Rect::new(20, 80, 60, 40),
            filled: false,
        },
        Shape::Ellipse {
            area: Rect::new(90, 80, 60, 40),
            filled: true,
        },
        Shape::Pen {
            points: (0..20)
                .map(|i| p(160.0 + i as f32 * 3.0, 90.0 + (i % 5) as f32))
                .collect(),
        },
        Shape::Highlight {
            area: Rect::new(230, 80, 50, 30),
        },
        Shape::Text {
            at: p(20.0, 135.0),
            text: "Hello\nthere".into(),
            size: 20.0,
        },
        Shape::Step {
            at: p(120.0, 155.0),
            number: 3,
            radius: 16.0,
        },
        Shape::Redact {
            area: Rect::new(150, 135, 40, 40),
            cover: Solid,
        },
        Shape::Redact {
            area: Rect::new(200, 135, 40, 40),
            cover: Pixelate,
        },
        Shape::Redact {
            area: Rect::new(250, 135, 40, 40),
            cover: Blur,
        },
    ]
}
