//! Encodes and decodes image files.
use image::codecs::{
    jpeg::JpegEncoder,
    png::{CompressionType, FilterType, PngEncoder},
    webp::WebPEncoder,
};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Limits};
use spyglass_core::{registry::Problem, Bitmap};
use std::io::Cursor;

/// The longest side that decoding and effects accept. Scrolling captures can be very tall.
pub const MAX_SIDE: u32 = 65_535;
/// 600 MB in memory. Far above a capture of several 4K monitors.
pub const MAX_PIXELS: u64 = 150_000_000;
const MAX_FILE: usize = 512 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// For saving at capture time: fast, and somewhat larger.
    PngFast,
    /// For export: the same pixels in a smaller file.
    PngSmall,
    /// 1 to 100. Clear parts become white.
    Jpeg { quality: u8 },
    /// Lossless.
    WebP,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::PngFast | Format::PngSmall => "png",
            Format::Jpeg { .. } => "jpg",
            Format::WebP => "webp",
        }
    }
    pub fn media_type(self) -> &'static str {
        match self {
            Format::PngFast | Format::PngSmall => "image/png",
            Format::Jpeg { .. } => "image/jpeg",
            Format::WebP => "image/webp",
        }
    }
    fn max_side(self) -> u32 {
        match self {
            Format::WebP => 16_383,
            Format::Jpeg { .. } => 65_535,
            _ => u32::MAX,
        }
    }
}

pub fn encode(image: &Bitmap, format: Format) -> Result<Vec<u8>, Problem> {
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 {
        return Err(Problem::new(
            "The image is empty",
            "encode of an image without pixels",
        ));
    }
    if w.max(h) > format.max_side() {
        let message = format!(
            "This image is too large for {}. Save it as PNG instead.",
            format.extension().to_uppercase()
        );
        return Err(Problem::new(message, format!("{w}x{h}")));
    }
    let mut out = Vec::new();
    let opaque = image
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[3] == 255);
    // Without the alpha channel the file is smaller and faster to write.
    let (data, kind) = match format {
        Format::Jpeg { .. } => (without_alpha(image, on_white), ExtendedColorType::Rgb8),
        _ if opaque => (
            without_alpha(image, |p| [p[0], p[1], p[2]]),
            ExtendedColorType::Rgb8,
        ),
        _ => (image.pixels().to_vec(), ExtendedColorType::Rgba8),
    };
    match format {
        Format::PngFast => {
            PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Up)
                .write_image(&data, w, h, kind)
        }
        Format::PngSmall => {
            PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive)
                .write_image(&data, w, h, kind)
        }
        Format::Jpeg { quality } => JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
            .write_image(&data, w, h, kind),
        Format::WebP => WebPEncoder::new_lossless(&mut out).write_image(&data, w, h, kind),
    }
    .map_err(|e| Problem::new("The image could not be saved in this format", e.to_string()))?;
    Ok(out)
}

fn without_alpha(image: &Bitmap, convert: impl Fn(&[u8]) -> [u8; 3]) -> Vec<u8> {
    let mut out = vec![0; image.pixels().len() / 4 * 3];
    for (to, from) in out
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(image.pixels().as_chunks::<4>().0.iter())
    {
        to.copy_from_slice(&convert(from));
    }
    out
}

fn on_white(p: &[u8]) -> [u8; 3] {
    let a = p[3] as u32;
    [p[0], p[1], p[2]].map(|c| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
}

/// Reads PNG, JPEG, WebP, GIF (first frame) and BMP. The type comes from the content, not from
/// a file name. A photo is turned upright.
pub fn decode(bytes: &[u8]) -> Result<Bitmap, Problem> {
    let unreadable = |e: &dyn std::fmt::Display| {
        Problem::new(
            "This file is not an image that Spyglass can read",
            e.to_string(),
        )
    };
    let too_large = |detail: String| Problem::new("This image is too large to open", detail);
    if bytes.len() > MAX_FILE {
        return Err(too_large(format!("{} bytes", bytes.len())));
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| unreadable(&e))?;
    let mut decoder = reader.into_decoder().map_err(|e| unreadable(&e))?;
    let (w, h) = decoder.dimensions();
    if w.max(h) > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
        return Err(too_large(format!("{w}x{h}")));
    }
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    // 16-bit PNG files need 8 bytes per pixel, plus room for the decoder itself.
    limits.max_alloc = Some(MAX_PIXELS * 8 + (64 << 20));
    decoder
        .set_limits(limits)
        .map_err(|e| too_large(e.to_string()))?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| unreadable(&e))?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let image = image.into_rgba8();
    let (w, h) = image.dimensions();
    Bitmap::from_rgba(w, h, image.into_raw()).map_err(|e| unreadable(&e))
}
