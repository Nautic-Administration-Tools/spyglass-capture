mod common;
use common::*;
use spyglass_core::{
    document::{Annotation, Cover, Shape},
    Rect,
};
use spyglass_render::edit::{self, Handle};

fn one(shape: Shape) -> Annotation {
    document([shape]).annotations.remove(0)
}

#[test]
fn drags_in_any_direction_give_the_same_rectangle() {
    let want = Rect::new(-5, 10, 25, 20);
    for (a, b) in [
        ((-5.0, 10.0), (20.0, 30.0)),
        ((20.0, 30.0), (-5.0, 10.0)),
        ((20.0, 10.0), (-5.0, 30.0)),
    ] {
        assert_eq!(edit::rect_from_drag(p(a.0, a.1), p(b.0, b.1)), want);
    }
    // Partial pixels are covered, which matters for redactions.
    assert_eq!(
        edit::rect_from_drag(p(1.4, 1.4), p(3.1, 3.1)),
        Rect::new(1, 1, 3, 3)
    );
    assert_eq!(
        edit::rect_from_drag(p(f32::NAN, 0.0), p(1.0, 1.0)),
        Rect::default()
    );
}

#[test]
fn hits_follow_the_drawn_shape() {
    let area = Rect::new(20, 20, 80, 60);
    let hollow = one(Shape::Box {
        area,
        filled: false,
    });
    assert!(edit::hit(&hollow, p(20.0, 50.0), 3.0) && !edit::hit(&hollow, p(60.0, 50.0), 3.0));
    assert!(edit::hit(
        &one(Shape::Box { area, filled: true }),
        p(60.0, 50.0),
        3.0
    ));
    let ring = one(Shape::Ellipse {
        area,
        filled: false,
    });
    assert!(edit::hit(&ring, p(100.0, 50.0), 3.0) && edit::hit(&ring, p(60.0, 18.0), 3.0));
    assert!(!edit::hit(&ring, p(60.0, 50.0), 3.0) && !edit::hit(&ring, p(22.0, 22.0), 3.0));
    let arrow = one(Shape::Arrow {
        from: p(0.0, 50.0),
        to: p(100.0, 50.0),
    });
    assert!(edit::hit(&arrow, p(50.0, 52.0), 1.0) && edit::hit(&arrow, p(79.0, 58.0), 1.0));
    assert!(!edit::hit(&arrow, p(50.0, 58.0), 1.0));
    let pen = one(Shape::Pen {
        points: vec![p(0.0, 0.0), p(50.0, 0.0), p(50.0, 50.0)],
    });
    assert!(edit::hit(&pen, p(51.0, 30.0), 1.0) && !edit::hit(&pen, p(25.0, 25.0), 1.0));
    let step = one(Shape::Step {
        at: p(50.0, 50.0),
        number: 1,
        radius: 10.0,
    });
    assert!(edit::hit(&step, p(58.0, 50.0), 0.0) && !edit::hit(&step, p(58.0, 58.0), 0.0));
}

#[test]
fn the_top_shape_wins_and_redactions_are_below() {
    let area = Rect::new(0, 0, 50, 50);
    let doc = document([
        Shape::Highlight { area },
        Shape::Box { area, filled: true },
        Shape::Redact {
            area: Rect::new(0, 0, 90, 90),
            cover: Cover::Solid,
        },
    ]);
    assert_eq!(edit::hit_test(&doc, p(25.0, 25.0), 2.0), Some(2));
    assert_eq!(edit::hit_test(&doc, p(80.0, 80.0), 2.0), Some(3));
    assert_eq!(edit::hit_test(&doc, p(200.0, 80.0), 2.0), None);
}

#[test]
fn moves_reach_outside_the_image_and_back() {
    for shape in every_shape() {
        let a = one(shape);
        let there = edit::moved(&a, -500.0, 25.0);
        let (old, new) = (edit::bounds(&a).unwrap(), edit::bounds(&there).unwrap());
        assert_eq!((new.x, new.y), (old.x - 500, old.y + 25));
        assert_eq!(edit::moved(&there, 500.0, -25.0), a);
    }
}

#[test]
fn every_handle_sits_on_the_bounds_and_can_flip() {
    let a = one(Shape::Box {
        area: Rect::new(20, 20, 40, 30),
        filled: false,
    });
    assert_eq!(edit::handles(&a).len(), 8);
    assert_eq!(
        edit::handle_at(&a, p(61.0, 49.0), 4.0),
        Some(Handle::BottomRight)
    );
    assert_eq!(edit::handle_at(&a, p(40.0, 35.0), 4.0), None);
    let area = |handle, x, y| edit::bounds(&edit::resized(&a, handle, p(x, y))).unwrap();
    assert_eq!(
        area(Handle::BottomRight, 100.0, 90.0),
        Rect::new(20, 20, 80, 70)
    );
    assert_eq!(
        area(Handle::BottomRight, 5.0, 10.0),
        Rect::new(5, 10, 15, 10)
    );
    assert_eq!(area(Handle::Left, 80.0, 500.0), Rect::new(60, 20, 20, 30));
    assert_eq!(area(Handle::Top, 0.0, -10.0), Rect::new(20, -10, 40, 60));

    let arrow = one(Shape::Arrow {
        from: p(0.0, 0.0),
        to: p(50.0, 50.0),
    });
    assert_eq!(
        edit::resized(&arrow, Handle::Start, p(90.0, 9.0)).shape,
        Shape::Arrow {
            from: p(90.0, 9.0),
            to: p(50.0, 50.0)
        }
    );
    let pen = one(Shape::Pen {
        points: vec![p(0.0, 0.0), p(10.0, 20.0)],
    });
    assert_eq!(
        edit::resized(&pen, Handle::Right, p(-10.0, 0.0)).shape,
        Shape::Pen {
            points: vec![p(0.0, 0.0), p(-10.0, 20.0)]
        }
    );
    // A flat stroke has no height to scale.
    let flat = one(Shape::Pen {
        points: vec![p(0.0, 5.0), p(10.0, 5.0)],
    });
    assert_eq!(edit::resized(&flat, Handle::Bottom, p(0.0, 50.0)), flat);
}

#[test]
fn text_and_badges_keep_their_proportions() {
    let text = one(Shape::Text {
        at: p(50.0, 50.0),
        text: "Hello".into(),
        size: 20.0,
    });
    let old = edit::bounds(&text).unwrap();
    let corner = p(50.0 - old.width as f32, 50.0 - old.height as f32);
    let bigger = edit::resized(&text, Handle::TopLeft, corner);
    let new = edit::bounds(&bigger).unwrap();
    assert!(new.right().abs_diff(old.right()) <= 1 && new.bottom().abs_diff(old.bottom()) <= 1);
    let Shape::Text { size, .. } = bigger.shape else {
        panic!()
    };
    assert!((38.0..42.0).contains(&size), "{size}");
    let Shape::Text { size, .. } = edit::resized(&text, Handle::BottomRight, p(-90.0, -90.0)).shape
    else {
        panic!()
    };
    assert_eq!(size, 6.0);
    let step = one(Shape::Step {
        at: p(50.0, 50.0),
        number: 1,
        radius: 10.0,
    });
    let Shape::Step { radius, .. } = edit::resized(&step, Handle::TopLeft, p(20.0, 40.0)).shape
    else {
        panic!()
    };
    assert_eq!(radius, 30.0);
}
