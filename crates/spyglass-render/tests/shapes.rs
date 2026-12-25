mod common;
use common::*;
use spyglass_core::{
    document::{Cover, Shape},
    Bitmap, Point, Rect,
};
use spyglass_render::{edit, measure_text, render};

fn drawn(shape: Shape) -> Bitmap {
    render(&flat(120, 100, WHITE), &document([shape]))
}

fn at(b: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    b.pixel(x, y).unwrap()
}

#[test]
fn arrow_grows_towards_its_head() {
    let b = drawn(Shape::Arrow {
        from: p(10.0, 50.0),
        to: p(110.0, 50.0),
    });
    let thick = |x: u32| (0..100).filter(|y| at(&b, x, *y) == RED).count();
    assert!(
        thick(20) >= 1 && thick(20) < thick(80),
        "{} {}",
        thick(20),
        thick(80)
    );
    assert!(thick(88) > 2 * thick(80));
    assert_eq!(at(&b, 107, 50), RED);
    assert_eq!(at(&b, 115, 50), WHITE);
}

#[test]
fn line_and_pen_have_round_ends_and_the_right_width() {
    let line = Shape::Line {
        from: p(20.0, 50.0),
        to: p(100.0, 50.0),
    };
    let pen = Shape::Pen {
        points: vec![p(20.0, 50.0), p(60.0, 50.0), p(100.0, 50.0)],
    };
    for shape in [line, pen] {
        let b = drawn(shape);
        assert_eq!((0..100).filter(|y| at(&b, 60, *y) == RED).count(), 4);
        assert_eq!(at(&b, 19, 50), RED);
        assert_eq!(at(&b, 10, 50), WHITE);
    }
    let dot = drawn(Shape::Pen {
        points: vec![p(50.0, 50.0)],
    });
    assert_eq!(at(&dot, 50, 50), RED);
}

#[test]
fn boxes_and_ellipses() {
    let area = Rect::new(20, 20, 80, 60);
    for filled in [false, true] {
        let middle = if filled { RED } else { WHITE };
        for shape in [Shape::Box { area, filled }, Shape::Ellipse { area, filled }] {
            let b = drawn(shape);
            assert_eq!(at(&b, 60, 50), middle);
            assert_eq!(at(&b, 60, 21), RED);
            assert_eq!(at(&b, 21, 50), RED);
            assert_ne!(at(&b, 19, 19), RED, "the corner is round");
        }
    }
}

#[test]
fn highlight_colours_paper_and_keeps_text_readable() {
    let area = Rect::new(10, 10, 50, 50);
    let mut doc = document([Shape::Highlight { area }]);
    doc.annotations[0].style.color = [255, 226, 60, 255];
    let light = render(&flat(80, 80, WHITE), &doc);
    assert_eq!(at(&light, 30, 30), [255, 226, 60, 255]);
    assert_eq!(at(&light, 9, 30), WHITE);
    let luma = |c: [u8; 4]| (c[0] as f32 * 0.3 + c[1] as f32 * 0.59 + c[2] as f32 * 0.11) / 255.0;
    let ink = at(&render(&flat(80, 80, [0, 0, 0, 255]), &doc), 30, 30);
    assert!(
        luma(at(&light, 30, 30)) - luma(ink) > 0.55,
        "black text on the marker: {ink:?}"
    );
    // On a dark screen the marker must be visible, and white text must stay lighter.
    let dark = at(&render(&flat(80, 80, [30, 30, 30, 255]), &doc), 30, 30);
    assert!(luma(dark) > 0.25 && luma(dark) < 0.5, "{dark:?}");
}

#[test]
fn text_has_an_edge_and_several_lines() {
    let text = Shape::Text {
        at: p(10.0, 10.0),
        text: "HI\nHI".into(),
        size: 32.0,
    };
    let b = render(&flat(120, 100, [40, 90, 200, 255]), &document([text]));
    let row_has = |rows: std::ops::Range<u32>, c| {
        rows.into_iter()
            .any(|y| (0..120).any(|x| at(&b, x, y) == c))
    };
    assert!(row_has(10..50, RED) && row_has(50..90, RED));
    let whiteish = b
        .pixels()
        .chunks(4)
        .any(|c| c[0] > 215 && c[1] > 215 && c[2] > 215);
    assert!(whiteish, "the contrast edge is missing");
}

#[test]
fn text_measurement_follows_size_and_lines() {
    let one = measure_text("Hello", 20.0);
    let two = measure_text("Hello\nHello", 20.0);
    let large = measure_text("Hello", 40.0);
    assert!(one.width > 20.0 && one.height == 25.0);
    assert_eq!((two.width, two.height), (one.width, 50.0));
    assert!((large.width / one.width - 2.0).abs() < 0.02);
    assert_eq!(measure_text("", 20.0).height, 25.0);
    assert_eq!(
        measure_text("a\n", 20.0).height,
        50.0,
        "the cursor needs the last empty line"
    );
}

#[test]
fn step_number_is_white_on_a_coloured_circle() {
    let b = drawn(Shape::Step {
        at: p(60.0, 50.0),
        number: 1,
        radius: 20.0,
    });
    assert_eq!(at(&b, 46, 50), RED);
    let ink: Vec<u32> = (45..76).filter(|x| at(&b, *x, 50) == WHITE).collect();
    assert!(
        ink.len() >= 2 && ink.iter().all(|x| (54..67).contains(x)),
        "{ink:?}"
    );
    let long = drawn(Shape::Step {
        at: p(60.0, 50.0),
        number: u32::MAX,
        radius: 20.0,
    });
    assert_eq!(at(&long, 60, 33), RED, "the number stays inside the circle");
}

#[test]
fn crop_comes_last() {
    let mut doc = document([Shape::Box {
        area: Rect::new(20, 20, 80, 60),
        filled: true,
    }]);
    doc.crop = Some(Rect::new(50, 40, 10, 5));
    let b = render(&flat(120, 100, WHITE), &doc);
    assert_eq!((b.width(), b.height()), (10, 5));
    assert!(b.pixels().chunks(4).all(|c| c == RED));
    doc.crop = Some(Rect::new(500, 0, 10, 10));
    assert_eq!(render(&flat(120, 100, WHITE), &doc).width(), 120);
}

#[test]
fn drawing_stays_inside_the_reported_bounds() {
    for shape in every_shape() {
        for width in [1.0, 4.0, 14.0] {
            let mut doc = document([shape.clone()]);
            doc.annotations[0].style.width = width;
            let base = flat(300, 200, [90, 120, 160, 255]);
            let out = render(&base, &doc);
            let ink = edit::ink_bounds(&doc.annotations[0]).unwrap();
            for y in 0..200 {
                for x in 0..300 {
                    let inside = ink.contains(x as i32, y as i32);
                    assert!(
                        inside || out.pixel(x, y) == base.pixel(x, y),
                        "{shape:?} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn untouched_pixels_of_a_clear_image_stay_exact() {
    let mut base = noise(300, 200, 5);
    for (i, px) in base
        .pixels_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        px[3] = (i % 256) as u8;
    }
    let doc = document([Shape::Line {
        from: p(20.0, 20.0),
        to: p(80.0, 20.0),
    }]);
    let out = render(&base, &doc);
    let ink = edit::ink_bounds(&doc.annotations[0]).unwrap();
    let changed = (0..60_000u32)
        .filter(|i| !ink.contains((i % 300) as i32, (i / 300) as i32))
        .filter(|i| out.pixel(i % 300, i / 300) != base.pixel(i % 300, i / 300))
        .count();
    assert_eq!(changed, 0);
    assert_eq!(out.pixel(50, 20), Some(RED));
}

fn strange_shapes(v: f32) -> Vec<Shape> {
    let huge = Rect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
    let mut out = vec![
        Shape::Arrow {
            from: p(v, 5.0),
            to: p(10.0, v),
        },
        Shape::Arrow {
            from: p(5.0, 5.0),
            to: p(5.0, 5.0),
        },
        Shape::Line {
            from: p(-v, 5.0),
            to: p(v, 6.0),
        },
        Shape::Pen {
            points: vec![p(1.0, 1.0), p(v, v), p(3.0, -v), p(9.0, 9.0)],
        },
        Shape::Pen { points: vec![] },
        Shape::Text {
            at: p(v, v),
            text: "far\u{0}\t😀 مرحبا".into(),
            size: v,
        },
        Shape::Text {
            at: p(0.0, 0.0),
            text: String::new(),
            size: 12.0,
        },
        Shape::Step {
            at: p(v, 1.0),
            number: u32::MAX,
            radius: v,
        },
        Shape::Step {
            at: p(1.0, 1.0),
            number: 0,
            radius: v,
        },
    ];
    for area in [
        huge,
        Rect::new(i32::MAX, 0, 9, 9),
        Rect::new(2, 2, 0, 0),
        Rect::new(-9, -9, 12, 1),
    ] {
        for filled in [true, false] {
            out.push(Shape::Box { area, filled });
            out.push(Shape::Ellipse { area, filled });
        }
        out.push(Shape::Highlight { area });
        for cover in [Cover::Solid, Cover::Pixelate, Cover::Blur] {
            out.push(Shape::Redact { area, cover });
        }
    }
    out
}

#[test]
fn unusable_coordinates_never_panic() {
    let values = [
        0.0,
        -50.0,
        9e3,
        4e4,
        1e6,
        1e20,
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    for v in values {
        for shape in strange_shapes(v) {
            for width in [4.0, v] {
                let mut doc = document([shape.clone()]);
                doc.annotations[0].style.width = width;
                for (w, h) in [(0, 0), (0, 5), (1, 1), (33, 20)] {
                    let out = render(&noise(w, h, 1), &doc);
                    assert_eq!((out.width(), out.height()), (w, h));
                }
                let a = &doc.annotations[0];
                let point = Point { x: v, y: v };
                edit::hit(a, point, v);
                edit::hit(a, p(5.0, 5.0), 3.0);
                edit::moved(a, v, v);
                edit::ink_bounds(a);
                for (handle, _) in edit::handles(a) {
                    edit::resized(a, handle, point);
                }
            }
        }
    }
}

#[test]
fn a_line_that_starts_far_outside_still_crosses_the_image() {
    let b = drawn(Shape::Line {
        from: p(-90_000.0, 50.0),
        to: p(90_000.0, 50.0),
    });
    assert_eq!(at(&b, 60, 50), RED);
    let b = drawn(Shape::Box {
        area: Rect::new(-50_000, -50_000, 100_000, 100_000),
        filled: true,
    });
    assert_eq!(at(&b, 60, 50), RED);
}
