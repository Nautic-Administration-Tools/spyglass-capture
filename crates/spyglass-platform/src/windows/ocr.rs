//! Text recognition with the engine that comes with Windows. Nothing leaves the computer.
use super::dib::over_white;
use crate::{TextRecognition, Word};
use anyhow::{Context, Result};
use image::{imageops, ImageBuffer, Rgba};
use spyglass_core::Bitmap;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Security::Cryptography::CryptographicBuffer;

/// Below this line height (in pixels) a second, enlarged pass follows: Windows misses small letters
/// and lone small words. Three times finds more lone words than two; above this height enlarging
/// gains nothing (see `small_letters`).
const SMALL: f32 = 14.0;
const ENLARGE: [f32; 2] = [3.0, 2.0];
/// Large pictures are read in pieces of this side, so they are never made smaller.
const TILE: u32 = 4096;
/// Wider than a word, so every word is whole in at least one piece.
const OVERLAP: u32 = 600;
/// Above this a second pass costs more memory and time than it is worth.
const LARGEST_ENLARGED: u64 = 40_000_000;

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
        let result = run(&engine, width, height, &pixels)?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            lines.push(line.Text()?.to_string_lossy());
        }
        Ok(lines.join("\n"))
    }

    fn lines(&self, image: &Bitmap) -> Result<Vec<Vec<Word>>> {
        self.after_glance(image, self.glance(image)?)
    }

    fn glance(&self, image: &Bitmap) -> Result<Vec<Vec<Word>>> {
        if image.width() == 0 || image.height() == 0 {
            return Ok(Vec::new());
        }
        read_at(&engine()?, image, 1.0)
    }

    fn after_glance(&self, image: &Bitmap, first: Vec<Vec<Word>>) -> Result<Vec<Vec<Word>>> {
        if image.width() == 0 || image.height() == 0 {
            return Ok(first);
        }
        let engine = engine()?;
        let area = u64::from(image.width()) * u64::from(image.height());
        let small = middle_height(&first).is_none_or(|height| height < SMALL);
        let scale = ENLARGE
            .into_iter()
            .find(|s| area * ((s * s) as u64) <= LARGEST_ENLARGED);
        match scale {
            Some(scale) if small => Ok(both(read_at(&engine, image, scale)?, first)),
            _ => Ok(first),
        }
    }
}

/// The pass that saw more, plus the words that only the other one saw.
fn both(second: Vec<Vec<Word>>, first: Vec<Vec<Word>>) -> Vec<Vec<Word>> {
    // Enlarging can lose large or faint letters.
    let (mut kept, other) = match letters(&second) * 10 >= letters(&first) * 9 {
        true => (second, first),
        false => (first, second),
    };
    let touches = |a: &Word, b: &Word| {
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    };
    let missed: Vec<Word> = other
        .into_iter()
        .flatten()
        // A lone sign that only one pass saw is more often dirt than text.
        .filter(|w| w.text.chars().filter(|c| c.is_alphanumeric()).count() >= 2)
        .filter(|w| !kept.iter().flatten().any(|k| touches(k, w)))
        .collect();
    kept.extend(missed.into_iter().map(|w| vec![w]));
    kept
}

fn letters(lines: &[Vec<Word>]) -> usize {
    let words = lines.iter().flatten();
    words
        .map(|w| w.text.chars().filter(|c| c.is_alphanumeric()).count())
        .sum()
}

fn middle_height(lines: &[Vec<Word>]) -> Option<f32> {
    let mut heights: Vec<f32> = lines
        .iter()
        .filter_map(|line| line.iter().map(|w| w.height).reduce(f32::max))
        .collect();
    heights.sort_by(f32::total_cmp);
    heights.get(heights.len() / 2).copied()
}

/// Where the pieces of one side start, and the part of each piece whose words count.
fn pieces(side: u32, tile: u32, overlap: u32) -> Vec<(u32, u32, f32, f32)> {
    let mut all = Vec::new();
    let mut start = 0;
    loop {
        let length = tile.min(side - start);
        let last = start + length >= side;
        let from = if start == 0 {
            f32::MIN
        } else {
            (start + overlap / 2) as f32
        };
        let to = if last {
            f32::MAX
        } else {
            (start + length - overlap / 2) as f32
        };
        all.push((start, length, from, to));
        if last {
            return all;
        }
        start += tile - overlap;
    }
}

/// Reads the picture made `scale` times as large, in pieces when that is too big for the engine.
fn read_at(engine: &OcrEngine, image: &Bitmap, scale: f32) -> Result<Vec<Vec<Word>>> {
    let tile = TILE.min(OcrEngine::MaxImageDimension()?);
    let overlap = OVERLAP.min(tile / 3);
    // In pixels of the picture itself.
    let (side, shared) = (
        (tile as f32 / scale) as u32,
        (overlap as f32 / scale) as u32,
    );
    let mut lines = Vec::new();
    for (top, height, from_y, to_y) in pieces(image.height(), side, shared) {
        for (left, width, from_x, to_x) in pieces(image.width(), side, shared) {
            let mut part = Vec::with_capacity(width as usize * height as usize * 4);
            for row in top..top + height {
                let from = (row as usize * image.width() as usize + left as usize) * 4;
                part.extend_from_slice(&image.pixels()[from..from + width as usize * 4]);
            }
            let part = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, part)
                .expect("the buffer holds width x height pixels");
            let part = match scale == 1.0 {
                true => part,
                false => imageops::resize(
                    &part,
                    ((width as f32 * scale) as u32).max(1),
                    ((height as f32 * scale) as u32).max(1),
                    imageops::FilterType::CatmullRom,
                ),
            };
            let (w, h) = part.dimensions();
            let part = Bitmap::from_rgba(w, h, part.into_raw())?;
            let (w, h, pixels) = prepare(&part, tile);
            for line in run(engine, w, h, &pixels)?.Lines()? {
                let mut words = Vec::new();
                for word in line.Words()? {
                    let rect = word.BoundingRect()?;
                    let word = Word {
                        text: word.Text()?.to_string_lossy(),
                        x: rect.X / scale + left as f32,
                        y: rect.Y / scale + top as f32,
                        width: rect.Width / scale,
                        height: rect.Height / scale,
                    };
                    let (x, y) = (word.x + word.width / 2.0, word.y + word.height / 2.0);
                    if x >= from_x && x < to_x && y >= from_y && y < to_y {
                        words.push(word);
                    }
                }
                if !words.is_empty() {
                    lines.push(words);
                }
            }
        }
    }
    Ok(lines)
}

fn run(engine: &OcrEngine, width: u32, height: u32, pixels: &[u8]) -> Result<OcrResult> {
    let buffer = CryptographicBuffer::CreateFromByteArray(pixels)?;
    let picture = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        i32::try_from(width)?,
        i32::try_from(height)?,
    )?;
    engine
        .RecognizeAsync(&picture)
        .and_then(|work| work.join())
        .context("Windows could not read text in this picture")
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

    #[test]
    fn pieces_cover_every_place_once() {
        for side in [1, 4096, 4097, 9000, 30_000] {
            let all = pieces(side, 4096, 600);
            for at in (0..side).step_by(7) {
                let x = at as f32;
                let owners = all.iter().filter(|p| x >= p.2 && x < p.3);
                assert_eq!(owners.count(), 1, "{at} of {side}");
            }
        }
    }

    #[test]
    fn a_word_seen_by_one_pass_is_kept() {
        let word = |text: &str, x| Word {
            text: text.into(),
            x,
            y: 0.0,
            width: 30.0,
            height: 10.0,
        };
        let second = vec![vec![word("Tern", 0.0), word("Fee", 100.0)]];
        let first = vec![vec![
            word("Tem", 1.0),
            word("Boat", 200.0),
            word(".", 300.0),
        ]];
        let all: Vec<_> = both(second, first).into_iter().flatten().collect();
        let all: Vec<_> = all.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(all, ["Tern", "Fee", "Boat"]);
    }

    #[test]
    fn words_have_places_also_across_pieces() {
        let image = draw(9000, 200, 40, &["Left side words"]);
        let mut wide = Bitmap::new(9000, 200);
        wide.pixels_mut().copy_from_slice(image.pixels());
        match WindowsOcr.lines(&wide) {
            Err(e) if e.to_string() == NO_LANGUAGE => println!("skipped: no language"),
            lines => {
                let words: Vec<_> = lines.unwrap().into_iter().flatten().collect();
                let text: Vec<_> = words.iter().map(|w| w.text.as_str()).collect();
                assert_eq!(text, ["Left", "side", "words"]);
                assert!(words[0].x >= 30.0 && words[0].x < 60.0, "{:?}", words[0]);
                assert!(words[0].height > 20.0 && words[0].height < 50.0);
            }
        }
    }

    /// Measures which enlargement reads small letters best:
    /// `cargo test -p spyglass-platform --release small_letters -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn small_letters() {
        let lines = [
            "Harbour planning for berth 4 starts at 09:15 on Monday",
            "The invoice number is INV-20817 and the total is 1,482.50",
            "Please confirm the tide table before the barge arrives",
            "Settings, History, Export selected items as a folder",
            "minimum illumination limit: 0O1lI rn m cl d vv w",
        ];
        let truth: Vec<&str> = lines.iter().flat_map(|l| l.split(' ')).collect();
        let engine = engine().unwrap();
        for size in [11, 12, 13, 15, 16, 20, 24, 32] {
            let image = draw(size * 32, size * 11, size, &lines);
            let mut report = format!("font {size}px:");
            for scale in [1.0, 1.5, 2.0, 3.0] {
                let started = std::time::Instant::now();
                let found = read_at(&engine, &image, scale).unwrap();
                let height = middle_height(&found).unwrap_or(0.0);
                let mut left: Vec<&str> = found.iter().flatten().map(|w| &*w.text).collect();
                let mut right = 0;
                for word in &truth {
                    if let Some(at) = left.iter().position(|w| w == word) {
                        left.swap_remove(at);
                        right += 1;
                    }
                }
                report += &format!(
                    "  x{scale} {right}/{} h{height:.0} {}ms",
                    truth.len(),
                    started.elapsed().as_millis()
                );
            }
            println!("{report}");
        }
    }
}
