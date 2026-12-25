mod common;
use common::*;
use spyglass_core::Bitmap;
use spyglass_render::{decode, encode, Format};

fn see_through() -> Bitmap {
    let mut b = noise(37, 21, 6);
    for (i, px) in b.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[3] = (i * 3 % 256) as u8;
    }
    b
}

#[test]
fn lossless_formats_return_the_same_pixels() {
    for format in [Format::PngFast, Format::PngSmall, Format::WebP] {
        for image in [noise(1, 1, 1), noise(37, 21, 6), see_through()] {
            let bytes = encode(&image, format).unwrap();
            assert_eq!(decode(&bytes).unwrap(), image, "{format:?}");
        }
    }
}

#[test]
fn jpeg_puts_clear_parts_on_white() {
    let mut image = flat(32, 32, [0, 0, 0, 0]);
    image.pixels_mut()[..32 * 16 * 4].copy_from_slice(&RED.repeat(32 * 16));
    let out = decode(&encode(&image, Format::Jpeg { quality: 95 }).unwrap()).unwrap();
    let near = |x, y, want: [u8; 4]| {
        out.pixel(x, y)
            .unwrap()
            .iter()
            .zip(want)
            .all(|(a, b)| a.abs_diff(b) < 8)
    };
    assert!(near(16, 4, RED) && near(16, 28, WHITE));
    let size = |quality| {
        encode(&noise(99, 99, 1), Format::Jpeg { quality })
            .unwrap()
            .len()
    };
    assert!(size(20) < size(90) && size(0) <= size(1));
}

#[test]
fn unusable_input_is_refused_with_a_message() {
    for format in [Format::PngFast, Format::Jpeg { quality: 80 }, Format::WebP] {
        assert!(encode(&Bitmap::new(0, 4), format).is_err());
        assert!(!format.extension().is_empty() && format.media_type().starts_with("image/"));
    }
    let wide = encode(&flat(20_000, 1, RED), Format::WebP).unwrap_err();
    assert!(wide.message.contains("PNG"));
    assert!(decode(b"").is_err() && decode(b"plain text").is_err());
    let png = encode(&noise(50, 50, 1), Format::PngFast).unwrap();
    assert!(decode(&png[..png.len() / 2]).is_err(), "a cut-off file");
}

#[test]
fn a_header_with_a_giant_size_is_refused_before_allocation() {
    // A valid BMP header that claims 60000 x 60000 pixels.
    let mut bmp = Vec::from(*b"BM");
    for v in [54u32, 0, 54, 40, 60_000, 60_000] {
        bmp.extend(v.to_le_bytes());
    }
    bmp.extend([1, 0, 24, 0]);
    bmp.extend([0; 24]);
    assert!(decode(&bmp).unwrap_err().message.contains("too large"));
}
