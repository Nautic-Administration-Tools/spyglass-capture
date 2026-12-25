mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Problem, Registry, SettingKind, Value, Values},
    Bitmap,
};
use spyglass_render::register_builtin;

fn registry() -> Registry {
    let mut r = Registry::default();
    register_builtin(&mut r).unwrap();
    r
}

fn run(id: &str, input: &Bitmap, values: &[(&str, Value)]) -> Result<Bitmap, Problem> {
    let values: Values = values
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    let id = format!("builtin.{id}");
    registry()
        .effect(&id)
        .unwrap()
        .apply(input, &values, &JobContext::default())
}

#[test]
fn six_effects_with_usable_defaults() {
    let mut r = registry();
    assert_eq!(r.effects().len(), 6);
    assert!(
        register_builtin(&mut r).is_err(),
        "a second registration is refused"
    );
    for e in r.effects() {
        for s in &e.descriptor().settings {
            if let SettingKind::Slider { min, max, default } = s.kind {
                assert!(min <= default && default <= max, "{}", s.id);
            }
        }
        for (w, h) in [(0, 0), (1, 1), (1, 40), (64, 48)] {
            e.apply(&noise(w, h, 4), &Values::new(), &JobContext::default())
                .unwrap();
        }
        let stopped = JobContext::default();
        stopped.cancel();
        assert!(e.apply(&noise(9, 9, 4), &Values::new(), &stopped).is_err());
    }
}

#[test]
fn damaged_settings_fall_back() {
    let wrong = [
        Value::Number(f64::NAN),
        Value::Text("x".into()),
        Value::Number(-1e300),
        Value::Toggle(true),
    ];
    for e in registry().effects() {
        for v in &wrong {
            let values: Values = e
                .descriptor()
                .settings
                .iter()
                .map(|s| (s.id.clone(), v.clone()))
                .collect();
            e.apply(&noise(30, 20, 4), &values, &JobContext::default())
                .unwrap();
        }
    }
}

#[test]
fn border_surrounds_the_image() {
    let base = noise(10, 8, 1);
    let blue = [0, 0, 255, 255];
    let out = run(
        "border",
        &base,
        &[("width", Value::Number(3.0)), ("color", Value::Color(blue))],
    )
    .unwrap();
    assert_eq!((out.width(), out.height()), (16, 14));
    for (x, y) in [(0, 0), (2, 7), (13, 7), (8, 2), (8, 11), (15, 13)] {
        assert_eq!(out.pixel(x, y), Some(blue));
    }
    assert_eq!(
        out.crop(spyglass_core::Rect::new(3, 3, 10, 8)).unwrap(),
        base
    );
}

#[test]
fn shadow_is_soft_and_leaves_the_image_alone() {
    let base = noise(80, 60, 1);
    let out = run("shadow", &base, &[("size", Value::Number(12.0))]).unwrap();
    assert_eq!((out.width(), out.height()), (104, 88));
    assert_eq!(
        out.crop(spyglass_core::Rect::new(12, 12, 80, 60)).unwrap(),
        base
    );
    let alpha = |x, y| out.pixel(x, y).unwrap()[3];
    assert!(
        alpha(52, 73) > alpha(52, 78) && alpha(52, 78) > alpha(52, 84),
        "fades out"
    );
    assert!(alpha(52, 0) == 0 && alpha(0, 87) <= 1 && alpha(52, 73) < 110);
}

#[test]
fn rounded_corners_are_clear_outside_the_circle() {
    let base = flat(60, 40, RED);
    let out = run("rounded-corners", &base, &[("radius", Value::Number(10.0))]).unwrap();
    for (x, y) in [(0, 0), (59, 0), (0, 39), (59, 39)] {
        assert_eq!(out.pixel(x, y), Some([0; 4]));
    }
    for (x, y) in [(10, 0), (0, 10), (30, 20), (4, 4), (55, 35)] {
        assert_eq!(out.pixel(x, y), Some(RED));
    }
}

#[test]
fn resize_keeps_colours_and_limits() {
    let n = Value::Number;
    let half = run("resize", &flat(100, 60, RED), &[("percent", n(50.0))]).unwrap();
    assert_eq!((half.width(), half.height()), (50, 30));
    assert!(half.pixels().chunks(4).all(|c| c == RED));
    let limited = run("resize", &flat(100, 60, RED), &[("longest-side", n(20.0))]).unwrap();
    assert_eq!((limited.width(), limited.height()), (20, 12));
    // Colour hidden in clear pixels must not leak into the result.
    let mut clear = flat(40, 40, [0, 255, 0, 0]);
    clear.pixels_mut()[..40 * 20 * 4].copy_from_slice(&RED.repeat(40 * 20));
    let small = run("resize", &clear, &[("percent", n(30.0))]).unwrap();
    assert!(small.pixels().chunks(4).all(|c| c[3] == 0 || c[1] < 60));
    let error = run(
        "resize",
        &flat(30_000, 3, RED),
        &[("percent", n(400.0)), ("longest-side", n(0.0))],
    );
    assert!(error.unwrap_err().message.contains("too large"));
}

#[test]
fn watermark_goes_where_asked() {
    let base = flat(300, 200, [40, 60, 90, 255]);
    let text = |v: &str| Value::Text(v.into());
    let changed = |out: &Bitmap, right: bool, low: bool| {
        (0..60_000u32)
            .filter(|i| (i % 300 >= 150) == right && (i / 300 >= 100) == low)
            .any(|i| out.pixel(i % 300, i / 300) != base.pixel(i % 300, i / 300))
    };
    for (position, right, low) in [
        ("Bottom right", true, true),
        ("Bottom left", false, true),
        ("Top right", true, false),
        ("Top left", false, false),
    ] {
        let out = run(
            "watermark",
            &base,
            &[("text", text("Draft")), ("position", text(position))],
        )
        .unwrap();
        for (r, l) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(changed(&out, r, l), (r, l) == (right, low), "{position}");
        }
    }
    assert_eq!(
        run("watermark", &base, &[("text", text("  "))]).unwrap(),
        base
    );
}

#[test]
fn greyscale_has_equal_channels() {
    let out = run("greyscale", &noise(40, 30, 8), &[]).unwrap();
    assert!(out
        .pixels()
        .chunks(4)
        .all(|c| c[0] == c[1] && c[1] == c[2] && c[3] == 255));
    let none = run(
        "greyscale",
        &noise(40, 30, 8),
        &[("strength", Value::Number(0.0))],
    )
    .unwrap();
    assert_eq!(none, noise(40, 30, 8));
}
