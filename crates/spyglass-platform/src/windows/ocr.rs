//! Text recognition with the engine that comes with Windows. Nothing leaves the computer.
use super::dib::over_white;
use crate::TextRecognition;
use anyhow::{Context, Result};
use image::{imageops, ImageBuffer, Rgba};
use spyglass_core::Bitmap;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

const NO_LANGUAGE: &str = "Windows has no language installed for text recognition. \
Open Settings > Time & language > Language & region and add a language with \
\"Optical character recognition\"";

/// Takes from tens of milliseconds to seconds, so run it as a job.
pub struct WindowsOcr;

impl TextRecognition for WindowsOcr {
    /// One line of text for each line in the image. Empty when there is no text.
    fn recognize(&self, image: &Bitmap) -> Result<String> {
        if image.width() == 0 || image.height() == 0 {
            return Ok(String::new());
        }
        let engine = engine()?;
        let limit = OcrEngine::MaxImageDimension()?;
        let (width, height, pixels) = prepare(image, limit);
        let buffer = CryptographicBuffer::CreateFromByteArray(&pixels)?;
        let picture = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            i32::try_from(width)?,
            i32::try_from(height)?,
        )?;
        let result = engine
            .RecognizeAsync(&picture)
            .and_then(|work| work.join())
            .context("Windows could not read text in this picture")?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            lines.push(line.Text()?.to_string_lossy());
        }
        Ok(lines.join("\n"))
    }
}

/// The user's own language first, otherwise any language that Windows can recognise.
fn engine() -> Result<OcrEngine> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    for language in OcrEngine::AvailableRecognizerLanguages()? {
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
            return Ok(engine);
        }
    }
    anyhow::bail!(NO_LANGUAGE)
}

/// Blue-green-red pixels on white, no side longer than `limit`.
fn prepare(image: &Bitmap, limit: u32) -> (u32, u32, Vec<u8>) {
    let mut pixels = Vec::with_capacity(image.pixels().len());
    for p in image.pixels().as_chunks::<4>().0 {
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| over_white(c, p[3]));
        pixels.extend_from_slice(&[b, g, r, 255]);
    }
    let (width, height) = (image.width(), image.height());
    let longest = width.max(height);
    if longest <= limit {
        return (width, height, pixels);
    }
    let shorter = |side: u32| {
        ((u64::from(side) * u64::from(limit) / u64::from(longest)) as u32).clamp(1, limit)
    };
    let full = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, pixels)
        .expect("the buffer holds width x height pixels");
    let small = imageops::thumbnail(&full, shorter(width), shorter(height));
    (small.width(), small.height(), small.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::*;

    /// Black text on a white picture that exists in memory only.
    fn draw(width: i32, height: i32, size: i32, lines: &[&str]) -> Bitmap {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let count = (width * height) as usize;
        // SAFETY: the section holds `count` pixels and outlives every use of `bits`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, bitmap.into());
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), count).fill(0x00ff_ffff);
            let font = CreateFontW(
                size,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            SelectObject(dc, font.into());
            SetTextColor(dc, COLORREF(0));
            for (i, line) in lines.iter().enumerate() {
                let text: Vec<u16> = line.encode_utf16().collect();
                assert!(TextOutW(dc, size, size / 2 + i as i32 * size * 2, &text).as_bool());
            }
            let _ = GdiFlush();
            let mut pixels = std::slice::from_raw_parts(bits.cast::<u8>(), count * 4).to_vec();
            pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|p| p[3] = 255);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteObject(font.into());
            Bitmap::from_rgba(width as u32, height as u32, pixels).unwrap()
        }
    }

    /// A computer without a recognition language must say so; that is correct behaviour too.
    fn read(image: &Bitmap) -> Option<String> {
        match WindowsOcr.recognize(image) {
            Err(e) if e.to_string() == NO_LANGUAGE => {
                println!("skipped: no recognition language on this computer");
                None
            }
            result => Some(result.unwrap()),
        }
    }

    #[test]
    fn lines_stay_separate() {
        let image = draw(
            700,
            200,
            36,
            &["Quick brown fox 12345", "Second line of text"],
        );
        let Some(text) = read(&image) else { return };
        assert_eq!(text, "Quick brown fox 12345\nSecond line of text");
    }

    #[test]
    fn tiny_and_blank_images_have_no_text() {
        for (width, height) in [(0, 0), (1, 1), (300, 2), (200, 200)] {
            let mut image = Bitmap::new(width, height);
            image.pixels_mut().fill(255);
            let Some(text) = read(&image) else { return };
            assert_eq!(text, "", "{width}x{height}");
        }
    }

    #[test]
    fn an_image_above_the_engine_limit_is_scaled_and_read() {
        let limit = OcrEngine::MaxImageDimension().unwrap();
        println!("engine limit: {limit}");
        let image = draw(limit as i32 + 2000, 300, 90, &["Very wide picture"]);
        let Some(text) = read(&image) else { return };
        assert_eq!(text, "Very wide picture");
    }

    #[test]
    fn scaling_keeps_the_shape_and_transparency_becomes_white() {
        let (width, height, pixels) = prepare(&Bitmap::new(400, 100), 200);
        assert_eq!((width, height), (200, 50));
        assert!(pixels.iter().all(|v| *v == 255));
        assert_eq!(prepare(&Bitmap::new(1, 900), 300).0, 1);
        let one = Bitmap::from_rgba(1, 1, vec![10, 20, 30, 255]).unwrap();
        assert_eq!(prepare(&one, 300).2, [30, 20, 10, 255]);
    }
}
