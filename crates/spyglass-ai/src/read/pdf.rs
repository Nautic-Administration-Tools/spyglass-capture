//! PDF files: the text that is in the file when it can be used, otherwise a picture of the page
//! read with the engine of Windows. One page at a time, so long files take no more memory.
mod ffi;
mod words;

use super::{layout, quick, save, Ask, Emit, Said, Sorry};
use anyhow::Result;
use ffi::{Page as Sheet, Pdfium};
use spyglass_core::{
    ai::{Page, PageSource},
    Bitmap,
};

/// Dots per inch of the picture that is read.
const DPI: f32 = 200.0;
const MOST_PIXELS: f32 = 24_000_000.0;
const LONGEST: f32 = 10_000.0;

/// `false`: the file asks for a password.
pub(super) fn read(ask: &Ask, emit: &mut Emit) -> Result<bool> {
    let missing = Sorry("The part for PDF files is not installed");
    let Some(folder) = &ask.pdfium else {
        return Err(missing.into());
    };
    let lib = Pdfium::load(folder).map_err(|error| error.context(missing))?;
    let damaged = Sorry("The PDF is damaged and cannot be opened");
    let Some(document) = lib
        .open(&ask.file)
        .map_err(|error| error.context(damaged))?
    else {
        return Ok(false);
    };
    let count = document.pages();
    emit(Said::Pages { count })?;
    let mut turn = 0;
    for index in 0..count {
        let number = index + 1;
        let done = match document.page(index) {
            Some(sheet) => one(ask, number, &sheet, &mut turn),
            None => Err(anyhow::anyhow!("page {number} could not be opened")),
        };
        // One bad page does not take the others with it.
        let said = done.unwrap_or_else(|error| {
            eprintln!("{error:#}");
            let message = match error.downcast_ref::<Sorry>() {
                Some(sorry) => sorry.0,
                None => "This page could not be read",
            };
            Said::Page {
                page: Page {
                    number,
                    check: Some(message.into()),
                    ..Page::default()
                },
                words: String::new(),
                picture: None,
                notes: Vec::new(),
            }
        });
        emit(said)?;
    }
    Ok(true)
}

fn one(ask: &Ask, number: u32, sheet: &Sheet, turn: &mut u8) -> Result<Said> {
    let mut source = PageSource::File;
    let mut laid = layout::Layout::default();
    let mut check = None;
    let mut image = None;
    let mut notes = Vec::new();
    if ask.text {
        let text = words::of(sheet.characters(), sheet.size());
        let (objects, covered) = sheet.drawn();
        if text.usable(objects, covered) {
            laid = layout::lay_out(text.words);
        } else if objects > 0 {
            match quick(ask, number, render(sheet, DPI / 72.0)?, turn, true) {
                Ok(read) => {
                    (laid, check, source) = (read.laid, read.check, PageSource::Quick);
                    (image, notes) = (Some(read.image), read.notes);
                }
                // Poor text from the file is better than none.
                Err(error) if !text.words.is_empty() => {
                    eprintln!("{error:#}");
                    laid = layout::lay_out(text.words);
                    check = Some("The text in this file looks broken".into());
                }
                Err(error) => return Err(error),
            }
        }
    }
    let wanted = ask
        .pictures
        .as_ref()
        .filter(|_| number <= ask.most_pictures);
    let picture = match wanted {
        Some(folder) => {
            let image = match image {
                Some(image) => image,
                None => {
                    let (w, h) = sheet.size();
                    let fit = match ask.longest {
                        0 => DPI / 72.0,
                        longest => longest as f32 / w.max(h).max(1.0),
                    };
                    render(sheet, fit)?
                }
            };
            Some(save(folder, number, ask.longest, image)?)
        }
        None => None,
    };
    Ok(Said::Page {
        page: Page {
            number,
            source,
            blocks: laid.blocks,
            check,
        },
        words: laid.words,
        picture,
        notes,
    })
}

/// A page can declare any size, so the pixels are limited.
fn render(sheet: &Sheet, scale: f32) -> Result<Bitmap> {
    let (w, h) = sheet.size();
    let (w, h) = (w.max(1.0), h.max(1.0));
    let scale = scale
        .min((MOST_PIXELS / (w * h)).sqrt())
        .min(LONGEST / w.max(h));
    let (width, height) = (((w * scale) as u32).max(1), ((h * scale) as u32).max(1));
    Bitmap::from_rgba(width, height, sheet.render(width, height)?)
}
