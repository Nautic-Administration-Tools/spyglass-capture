//! Pictures: decoded with limits, turned as the camera held them, one page each. A TIFF file can
//! hold several pages.
use super::{layout, quick, save, Ask, Emit, Looked, Said, Sorry};
use anyhow::Result;
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use spyglass_core::{
    ai::{Page, PageSource},
    Bitmap,
};
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader, Cursor, Seek},
};

/// A file of a few kilobytes can ask for gigabytes of pixels.
const MOST_PIXELS: u64 = 100_000_000;
const MOST_BYTES: u64 = 1 << 30;
const MOST_PAGES: usize = 2000;

const DAMAGED: Sorry = Sorry("The picture is damaged or of a kind that Spyglass cannot open");
const TOO_LARGE: Sorry = Sorry("The picture is too large to open");

pub(super) fn read(ask: &Ask, emit: &mut Emit) -> Result<()> {
    let file = fs::File::open(&ask.file).map_err(|_| Sorry("The file could not be opened"))?;
    let reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    if reader.format() != Some(ImageFormat::Tiff) {
        // A photo of a page, not a screenshot.
        let paper = reader.format() == Some(ImageFormat::Jpeg);
        let image = decode(reader)?;
        emit(Said::Pages { count: 1 })?;
        return page(ask, 1, image, (&mut 0, paper), emit);
    }
    drop(reader);
    if fs::metadata(&ask.file)?.len() > MOST_BYTES / 2 {
        return Err(TOO_LARGE.into());
    }
    let mut data = fs::read(&ask.file)?;
    let starts = tiff_pages(&data);
    if starts.is_empty() {
        return Err(DAMAGED.into());
    }
    emit(Said::Pages {
        count: starts.len() as u32,
    })?;
    let mut turn = 0;
    for (number, start) in (1..).zip(&starts) {
        first_is(&mut data, *start);
        let reader = ImageReader::with_format(Cursor::new(&data[..]), ImageFormat::Tiff);
        match decode(reader) {
            Ok(image) => page(ask, number, image, (&mut turn, true), emit)?,
            Err(error) if starts.len() == 1 => return Err(error),
            Err(error) => {
                eprintln!("{error:#}");
                emit(Said::Page {
                    page: Page {
                        number,
                        check: Some("This page could not be read".into()),
                        ..Page::default()
                    },
                    words: String::new(),
                    picture: None,
                    notes: Vec::new(),
                })?;
            }
        }
    }
    Ok(())
}

fn decode<R: BufRead + Seek>(mut reader: ImageReader<R>) -> Result<Bitmap> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(refusal)?;
    let (width, height) = decoder.dimensions();
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    if u64::from(width) * u64::from(height) > MOST_PIXELS || decoder.total_bytes() > MOST_BYTES {
        return Err(TOO_LARGE.into());
    }
    let mut image = DynamicImage::from_decoder(decoder).map_err(refusal)?;
    image.apply_orientation(turned);
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    Bitmap::from_rgba(width, height, image.into_raw())
}

fn refusal(error: image::ImageError) -> Sorry {
    eprintln!("{error}");
    match error {
        image::ImageError::Limits(_) => TOO_LARGE,
        _ => DAMAGED,
    }
}

fn page(
    ask: &Ask,
    number: u32,
    image: Bitmap,
    (turn, paper): (&mut u8, bool),
    emit: &mut Emit,
) -> Result<()> {
    let Looked {
        laid,
        check,
        image,
        notes,
    } = match ask.text {
        true => quick(ask, number, image, turn, paper)?,
        false => Looked {
            laid: layout::Layout::default(),
            check: None,
            image,
            notes: Vec::new(),
        },
    };
    let picture = match &ask.pictures {
        Some(folder) => Some(save(folder, number, ask.longest, image)?),
        None => None,
    };
    emit(Said::Page {
        page: Page {
            number,
            source: PageSource::Quick,
            blocks: laid.blocks,
            check,
        },
        words: laid.words,
        picture,
        notes,
    })
}

/// Where each page of a TIFF file starts. Small copies of a page are not pages.
fn tiff_pages(data: &[u8]) -> Vec<u64> {
    let little = data.starts_with(b"II");
    let number = |at: u64, size: usize| -> Option<u64> {
        let at = usize::try_from(at).ok()?;
        let bytes = data.get(at..at.checked_add(size)?)?;
        let add = |all: u64, b: &u8| all << 8 | u64::from(*b);
        Some(match little {
            true => bytes.iter().rev().fold(0, add),
            false => bytes.iter().fold(0, add),
        })
    };
    let big = number(2, 2) == Some(43);
    let (first, count_size, entry, offset) = match big {
        true => (8, 8, 20, 8),
        false => (4, 2, 12, 4),
    };
    let mut pages = Vec::new();
    let mut seen = HashSet::new();
    let mut next = number(first, offset);
    while let Some(start) = next.filter(|s| *s != 0 && pages.len() < MOST_PAGES) {
        if !seen.insert(start) {
            break;
        }
        let Some(count) = number(start, count_size).filter(|c| *c < 10_000) else {
            break;
        };
        let entries = start + count_size as u64;
        let small = (0..count).any(|i| {
            let at = entries + i * entry;
            // NewSubfileType, with the bit for a reduced copy.
            number(at, 2) == Some(254)
                && number(at + if big { 12 } else { 8 }, 4).is_some_and(|v| v & 1 == 1)
        });
        if !small {
            pages.push(start);
        }
        next = number(entries + count * entry, offset);
    }
    pages
}

/// Points the header at another page, so that the decoder reads that one.
fn first_is(data: &mut [u8], start: u64) {
    let little = data.starts_with(b"II");
    let big = data.get(if little { 2 } else { 3 }) == Some(&43);
    match (big, little) {
        (false, true) => data[4..8].copy_from_slice(&(start as u32).to_le_bytes()),
        (false, false) => data[4..8].copy_from_slice(&(start as u32).to_be_bytes()),
        (true, true) => data[8..16].copy_from_slice(&start.to_le_bytes()),
        (true, false) => data[8..16].copy_from_slice(&start.to_be_bytes()),
    }
}
