mod common;
use common::*;
use spyglass_core::{
    document::{Cover, Document, Shape},
    Bitmap, Rect,
};
use spyglass_render::{edit, render, Preview};

/// Largest difference in any channel. Smooth edges may round differently per part.
fn difference(a: &Bitmap, b: &Bitmap) -> u8 {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    a.pixels()
        .iter()
        .zip(b.pixels())
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

#[test]
fn unscaled_preview_equals_the_export() {
    let doc = document(every_shape());
    let base = noise(300, 200, 7);
    let view = Preview::new(&base, &doc, 1000, 1000);
    assert_eq!(view.scale(), 1.0);
    assert_eq!(*view.frame(), render(&base, &doc));
}

#[test]
fn every_edit_gives_the_same_picture_as_a_fresh_start() {
    let base = noise(300, 200, 7);
    for max in [1000, 140] {
        let mut doc = document(every_shape());
        let mut view = Preview::new(&base, &doc, max, max);
        let check = |view: &mut Preview, doc: &Document, what: &str| {
            let before = view.frame().clone();
            let dirty = view.update(&base, doc);
            let fresh = Preview::new(&base, doc, max, max);
            let off = difference(view.frame(), fresh.frame());
            // Moving the origin can round a point differently, which shifts one edge pixel.
            let pixels = view
                .frame()
                .pixels()
                .chunks(4)
                .zip(fresh.frame().pixels().chunks(4));
            let visible = pixels
                .filter(|(a, b)| (0..4).any(|c| a[c].abs_diff(b[c]) > 2))
                .count();
            assert!(
                off <= 16 && visible <= 6,
                "{what} at {max}: {off}, {visible} pixels"
            );
            for y in 0..before.height() {
                for x in 0..before.width() {
                    let inside = dirty.is_some_and(|d| d.contains(x as i32, y as i32));
                    assert!(
                        inside || before.pixel(x, y) == view.frame().pixel(x, y),
                        "{what}"
                    );
                }
            }
        };
        for i in 0..doc.annotations.len() {
            doc.annotations[i] = edit::moved(&doc.annotations[i], 13.0, -9.0);
            check(&mut view, &doc, "move");
        }
        doc.annotations.swap(3, 9);
        check(&mut view, &doc, "order");
        doc.annotations.remove(10);
        check(&mut view, &doc, "remove");
        let area = Rect::new(140, 100, 120, 60);
        let mut extra = document([Shape::Redact {
            area,
            cover: Cover::Blur,
        }])
        .annotations;
        extra[0].id = 77;
        doc.annotations.append(&mut extra);
        check(&mut view, &doc, "add");
        doc.annotations[2].id = 77;
        check(&mut view, &doc, "double id");
        doc.annotations.clear();
        check(&mut view, &doc, "clear");
    }
}

#[test]
fn no_change_means_no_work_and_small_changes_stay_small() {
    let base = noise(300, 200, 7);
    let mut doc = document(every_shape());
    let mut view = Preview::new(&base, &doc, 1000, 1000);
    assert_eq!(view.update(&base, &doc), None);
    doc.annotations[1] = edit::moved(&doc.annotations[1], 2.0, 0.0);
    let dirty = view.update(&base, &doc).unwrap();
    assert!(dirty.width < 90 && dirty.height < 60, "{dirty:?}");
}

#[test]
fn preview_never_enlarges_and_accepts_tiny_images() {
    let doc = document(every_shape());
    for (w, h) in [(0, 0), (1, 1), (5000, 1), (1, 3000)] {
        let base = noise(w, h, 2);
        let mut view = Preview::new(&base, &doc, 100, 100);
        assert!(view.scale() <= 1.0 && view.frame().width() <= 100 && view.frame().height() <= 100);
        view.update(&base, &Document::default());
    }
}

/// These shapes use many tiles, and most tiles are skipped.
#[test]
fn large_thin_shapes_leave_no_traces() {
    let base = noise(1400, 1000, 7);
    let area = Rect::new(60, 60, 1200, 860);
    let wave = |i: i32| p(30.0 + i as f32 * 90.0, 500.0 + (i % 3) as f32 * 300.0);
    let shapes = vec![
        Shape::Arrow {
            from: p(10.0, 10.0),
            to: p(1380.0, 950.0),
        },
        Shape::Line {
            from: p(1390.0, 5.0),
            to: p(5.0, 990.0),
        },
        Shape::Box {
            area,
            filled: false,
        },
        Shape::Ellipse {
            area,
            filled: false,
        },
        Shape::Pen {
            points: (0..15).map(wave).collect(),
        },
        Shape::Highlight {
            area: Rect::new(300, 300, 700, 100),
        },
    ];
    for (max, width) in [(2000, 1.0), (2000, 30.0), (900, 4.0), (300, 12.0)] {
        let mut doc = document(shapes.clone());
        doc.annotations
            .iter_mut()
            .for_each(|a| a.style.width = width);
        let mut view = Preview::new(&base, &doc, max, max);
        for i in 0..doc.annotations.len() {
            doc.annotations[i] = edit::moved(&doc.annotations[i], 21.0, 17.0);
            view.update(&base, &doc);
            let fresh = Preview::new(&base, &doc, max, max);
            // A long edge that is cut at each tile moves by up to 1/16 pixel, which is not
            // visible. A part that was wrongly skipped differs much more.
            let off = difference(view.frame(), fresh.frame());
            assert!(off <= 64, "{i} at {max}: {off}");
        }
    }
}
