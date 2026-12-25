//! Clipboard bitmaps: a bitmap file without its file header. No system calls here.
use anyhow::{ensure, Result};
use image::codecs::bmp::BmpDecoder;
use image::{DynamicImage, ImageDecoder};
use spyglass_core::Bitmap;
use std::borrow::Cow;
use std::io::Cursor;

const INFO_HEADER: usize = 40;
const V5_HEADER: usize = 124;
/// Larger pictures are damaged data rather than something a person copied.
const MOST_PIXELS: u64 = 1 << 28;

pub fn is_opaque(image: &Bitmap) -> bool {
    image
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[3] == 255)
}

/// Colour placed on white. Programs without transparency support would show black instead.
pub fn over_white(value: u8, alpha: u8) -> u8 {
    let (value, alpha) = (u32::from(value), u32::from(alpha));
    ((value * alpha + 255 * (255 - alpha) + 127) / 255) as u8
}

/// CF_DIB: plain 32-bit colour that every program reads.
pub fn encode_opaque(image: &Bitmap) -> Result<Vec<u8>> {
    let mut out = header(image, INFO_HEADER)?;
    append_rows(&mut out, image, |p| {
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| over_white(c, p[3]));
        [b, g, r, 255]
    });
    Ok(out)
}

/// CF_DIBV5: the same picture with its transparency.
pub fn encode_v5(image: &Bitmap) -> Result<Vec<u8>> {
    let mut out = header(image, V5_HEADER)?;
    let mut put = |at: usize, value: u32| out[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(16, 3); // BI_BITFIELDS
    put(40, 0x00ff_0000); // red
    put(44, 0x0000_ff00); // green
    put(48, 0x0000_00ff); // blue
    put(52, 0xff00_0000); // alpha
    put(56, 0x7352_4742); // "sRGB"
    put(108, 4); // LCS_GM_IMAGES
    append_rows(&mut out, image, |p| [p[2], p[1], p[0], p[3]]);
    Ok(out)
}

fn header(image: &Bitmap, size: usize) -> Result<Vec<u8>> {
    ensure!(
        image.width() > 0 && image.height() > 0,
        "The picture is empty"
    );
    let bytes = u32::try_from(image.pixels().len())?;
    let mut out = Vec::with_capacity(size + bytes as usize);
    out.extend((size as u32).to_le_bytes());
    out.extend(i32::try_from(image.width())?.to_le_bytes());
    out.extend(i32::try_from(image.height())?.to_le_bytes()); // positive: bottom row first
    out.extend(1u16.to_le_bytes()); // planes
    out.extend(32u16.to_le_bytes());
    out.extend(0u32.to_le_bytes()); // BI_RGB
    out.extend(bytes.to_le_bytes());
    out.resize(size, 0);
    Ok(out)
}

fn append_rows(out: &mut Vec<u8>, image: &Bitmap, convert: impl Fn(&[u8; 4]) -> [u8; 4]) {
    for row in image
        .pixels()
        .chunks_exact(image.width() as usize * 4)
        .rev()
    {
        out.extend(row.as_chunks::<4>().0.iter().flat_map(&convert));
    }
}

pub fn decode(data: &[u8]) -> Result<Bitmap> {
    let data = with_repeated_masks(data);
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(&data))?;
    let (width, height) = decoder.dimensions();
    ensure!(
        u64::from(width) * u64::from(height) <= MOST_PIXELS,
        "The copied picture is too large"
    );
    let mut pixels = DynamicImage::from_decoder(decoder)?.into_rgba8().into_raw();
    // Some programs announce transparency but leave it zero, which would hide the whole picture.
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
    }
    Bitmap::from_rgba(width, height, pixels)
}

/// Newer headers hold the colour masks themselves. Some programs repeat the masks after the header,
/// others start the picture there. The decoder expects the repetition, so add it when it is missing.
fn with_repeated_masks(data: &[u8]) -> Cow<'_, [u8]> {
    let number = |at: usize| {
        let bytes = data.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let size = match number(0) {
        Some(size @ (108 | 124)) => size as usize,
        _ => return Cow::Borrowed(data),
    };
    let (Some(3), Some(masks)) = (number(16), data.get(40..52)) else {
        return Cow::Borrowed(data);
    };
    if data.len() < size || data[size..].starts_with(masks) {
        return Cow::Borrowed(data);
    }
    Cow::Owned([&data[..size], masks, &data[size..]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Bitmap {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, //
            1, 2, 3, 255, 40, 50, 60, 200, 255, 255, 255, 255,
        ];
        Bitmap::from_rgba(3, 2, pixels).unwrap()
    }

    #[test]
    fn v5_keeps_every_pixel_and_its_transparency() {
        assert_eq!(decode(&encode_v5(&sample()).unwrap()).unwrap(), sample());
    }

    #[test]
    fn colour_masks_repeated_after_the_header_are_not_taken_for_pixels() {
        let mut data = encode_v5(&sample()).unwrap();
        let masks = data[40..52].to_vec();
        data.splice(V5_HEADER..V5_HEADER, masks);
        assert_eq!(decode(&data).unwrap(), sample());
    }

    #[test]
    fn plain_bitmap_is_opaque_and_on_white() {
        let image = decode(&encode_opaque(&sample()).unwrap()).unwrap();
        assert!(is_opaque(&image));
        assert_eq!(image.pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(image.pixel(1, 0), Some([127, 255, 127, 255]));
        assert_eq!(image.pixel(2, 0), Some([255, 255, 255, 255]));
        assert_eq!(image.pixel(0, 1), Some([1, 2, 3, 255]));
    }

    #[test]
    fn announced_but_unused_transparency_is_ignored() {
        let mut image = sample();
        image
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 0);
        assert!(is_opaque(&decode(&encode_v5(&image).unwrap()).unwrap()));
    }

    #[test]
    fn damaged_data_is_an_error() {
        let whole = encode_v5(&sample()).unwrap();
        for length in 0..whole.len() {
            assert!(
                decode(&whole[..length]).is_err(),
                "{length} bytes were accepted"
            );
        }
        let mut huge = encode_opaque(&sample()).unwrap();
        huge[4..8].copy_from_slice(&60_000i32.to_le_bytes());
        huge[8..12].copy_from_slice(&60_000i32.to_le_bytes());
        assert!(decode(&huge).is_err());
        assert!(encode_v5(&Bitmap::new(0, 5)).is_err());
    }

    #[test]
    fn classic_24_bit_bitmap_is_read() {
        // Two pixels per row need two bytes of padding. The bottom row comes first.
        let mut data = encode_opaque(&Bitmap::new(2, 2)).unwrap();
        data.truncate(INFO_HEADER);
        data[14] = 24;
        data[20..24].copy_from_slice(&16u32.to_le_bytes());
        data.extend([3, 2, 1, 6, 5, 4, 0, 0, 9, 8, 7, 12, 11, 10, 0, 0]);
        let image = decode(&data).unwrap();
        assert_eq!(
            image.pixels(),
            [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]
        );
    }
}
