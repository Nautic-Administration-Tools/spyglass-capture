mod common;
use common::*;
use spyglass_core::{
    document::{Cover, Document, Shape},
    Bitmap, Rect,
};
use spyglass_render::{render, Preview};

/// Two images that differ only inside `area`.
fn pair(area: Rect) -> (Bitmap, Bitmap) {
    let first = noise(200, 150, 1);
    let mut second = first.clone();
    let other = noise(200, 150, 99);
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let i = (y as usize * 200 + x as usize) * 4;
            second.pixels_mut()[i..i + 4].copy_from_slice(&other.pixels()[i..i + 4]);
        }
    }
    assert_ne!(first, second);
    (first, second)
}

fn cover(area: Rect, cover: Cover) -> Shape {
    Shape::Redact { area, cover }
}

#[test]
fn solid_output_holds_nothing_of_the_original() {
    let area = Rect::new(60, 40, 50, 40);
    let (first, second) = pair(area);
    let beside = Rect::new(40, 30, 40, 40);
    let lists: Vec<Vec<Shape>> = vec![
        vec![cover(area, Cover::Solid)],
        // A blur or mosaic that overlaps the cover must not carry covered pixels along.
        vec![cover(beside, Cover::Blur), cover(area, Cover::Solid)],
        vec![cover(area, Cover::Solid), cover(beside, Cover::Blur)],
        vec![cover(beside, Cover::Pixelate), cover(area, Cover::Solid)],
        // A marker multiplies with what is below it, also when it was added first.
        vec![
            Shape::Highlight {
                area: Rect::new(50, 30, 80, 80),
            },
            cover(area, Cover::Solid),
        ],
        every_shape()
            .into_iter()
            .chain([cover(area, Cover::Solid)])
            .collect(),
    ];
    for shapes in lists {
        let mut doc = document(shapes);
        // A see-through colour must not weaken the cover.
        doc.annotations.iter_mut().for_each(|a| {
            if matches!(a.shape, Shape::Redact { .. }) {
                a.style.color = [0, 0, 0, 40]
            }
        });
        assert_eq!(
            render(&first, &doc),
            render(&second, &doc),
            "{:?}",
            doc.annotations
        );
        for max in [70, 500] {
            let small = |b| Preview::new(b, &doc, max, max).frame().clone();
            assert_eq!(
                small(&first),
                small(&second),
                "preview of {:?}",
                doc.annotations
            );
        }
        // The same when the cover is added to an open preview.
        let updated = |b: &Bitmap| {
            let mut view = Preview::new(b, &Document::default(), 70, 70);
            view.update(b, &doc);
            view.frame().clone()
        };
        assert_eq!(updated(&first), updated(&second));
    }
}

#[test]
fn solid_uses_its_colour_and_exact_edges() {
    let doc = document([cover(Rect::new(10, 10, 20, 20), Cover::Solid)]);
    let base = noise(40, 40, 3);
    let out = render(&base, &doc);
    for y in 0..40 {
        for x in 0..40 {
            let inside = (10..30).contains(&x) && (10..30).contains(&y);
            assert_eq!(
                out.pixel(x, y),
                if inside { Some(RED) } else { base.pixel(x, y) }
            );
        }
    }
}

#[test]
fn soft_covers_read_only_inside_their_area() {
    let area = Rect::new(60, 40, 50, 40);
    let (first, second) = pair(area);
    for kind in [Cover::Pixelate, Cover::Blur] {
        // The area around it differs, the area itself does not.
        let doc = document([cover(area, kind)]);
        let mut inverse = noise(200, 150, 50);
        for y in 40..80usize {
            let i = (y * 200 + 60) * 4;
            inverse.pixels_mut()[i..i + 200].copy_from_slice(&first.pixels()[i..i + 200]);
        }
        let (a, b) = (render(&first, &doc), render(&inverse, &doc));
        assert_eq!(a.crop(area), b.crop(area), "{kind:?}");
        // Outside, nothing changes.
        let c = render(&second, &doc);
        for (x, y) in [(59, 50), (110, 50), (80, 39), (80, 80)] {
            assert_eq!(a.pixel(x, y), first.pixel(x, y));
            assert_eq!(c.pixel(x, y), first.pixel(x, y));
        }
        // The detail is gone: neighbours are nearly equal in what was noise.
        let part = a.crop(area).unwrap();
        let steps: Vec<u8> = part
            .pixels()
            .chunks(4)
            .zip(part.pixels().chunks(4).skip(1))
            .map(|(a, b)| a[0].abs_diff(b[0]))
            .collect();
        let mean = steps.iter().map(|s| *s as f32).sum::<f32>() / steps.len() as f32;
        assert!(mean < 6.0, "{kind:?}: {mean}");
    }
}
