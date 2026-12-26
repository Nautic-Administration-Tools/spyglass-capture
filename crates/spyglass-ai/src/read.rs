//! The child that opens pictures and PDF files. It gets one `Ask` as a line on its standard input,
//! answers with a line for each `Said`, and ends. A damaged file can end only this process.
mod layout;
mod pdf;
mod picture;
mod turn;
mod unread;

use anyhow::{Context, Result};
use image::ImageFormat;
use serde::{Deserialize, Serialize};
use spyglass_core::{ai::Page, Bitmap};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub file: PathBuf,
    /// Reads the words with the engine of Windows, or takes them from the PDF when they are there.
    pub text: bool,
    /// The folder with pdfium.dll. Only for PDF files.
    pub pdfium: Option<PathBuf>,
    /// Also writes each page as `page-<number>.png` into this folder, for the vision model.
    pub pictures: Option<PathBuf>,
    /// The longest side of those pictures.
    pub longest: u32,
    /// Only the first pages get one.
    pub most_pictures: u32,
    /// Writes what Windows left out of a page, such as handwriting, as pictures into this folder.
    pub notes: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "said")]
pub enum Said {
    /// Comes first.
    Pages { count: u32 },
    Page {
        page: Page,
        /// All words that were found, in reading order, to compare with another engine.
        words: String,
        picture: Option<PathBuf>,
        /// What was not read, from top to bottom.
        #[serde(default)]
        notes: Vec<Note>,
    },
    /// The PDF opens only with a password.
    Password,
    /// One sentence without its full stop.
    Failed { message: String },
    /// Comes last.
    Done,
}

/// A piece of a page that was not read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub picture: PathBuf,
    /// It stands above all that was read, so its text comes first.
    pub above: bool,
}

/// What Windows made of a page.
struct Looked {
    laid: layout::Layout,
    /// Why somebody should look.
    check: Option<String>,
    /// The right way up.
    image: Bitmap,
    notes: Vec<Note>,
}

const NOT_READ: &str = "Something on this page was not read, such as handwriting";

type Emit<'a> = dyn FnMut(Said) -> Result<()> + 'a;

/// A reason to stop that is told to the user in these words.
#[derive(Debug)]
struct Sorry(&'static str);

impl std::fmt::Display for Sorry {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Sorry {}

/// `Password` and `Failed` are the last line when they come; `Done` only follows a whole file.
pub fn serve() -> Result<()> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let ask: Ask = serde_json::from_str(&line).context("The request could not be understood")?;
    let mut out = io::stdout().lock();
    answer(&ask, &mut |said| {
        serde_json::to_writer(&mut out, &said)?;
        out.write_all(b"\n")?;
        Ok(out.flush()?)
    })
}

fn answer(ask: &Ask, emit: &mut Emit) -> Result<()> {
    let done = is_pdf(&ask.file).and_then(|pdf| match pdf {
        true => pdf::read(ask, emit),
        false => picture::read(ask, emit).map(|()| true),
    });
    match done {
        Ok(true) => emit(Said::Done),
        Ok(false) => emit(Said::Password),
        Err(error) => {
            eprintln!("{error:#}");
            // Only sentences written for the user are passed on; the rest names no cause.
            let message = match error.downcast_ref::<Sorry>() {
                Some(sorry) => sorry.0.to_owned(),
                None => "This file could not be read".to_owned(),
            };
            emit(Said::Failed { message })
        }
    }
}

fn is_pdf(file: &Path) -> Result<bool> {
    let mut start = Vec::new();
    fs::File::open(file)
        .map_err(|_| Sorry("The file could not be opened"))?
        .take(1024)
        .read_to_end(&mut start)?;
    Ok(start.windows(5).any(|w| w == b"%PDF-"))
}

/// The words that Windows finds, laid out. `turn` goes from page to page. `paper`: a scan or a photo,
/// where handwriting is likely. On a screen everything that is not text is a picture.
fn quick(ask: &Ask, number: u32, image: Bitmap, turn: &mut u8, paper: bool) -> Result<Looked> {
    let eyes = spyglass_platform::text_recognition();
    let (image, lines) = turn::upright(eyes.as_ref(), image, turn)
        .and_then(|(image, seen)| Ok((eyes.after_glance(&image, seen)?, image)))
        .map(|(lines, image)| (image, lines))
        .map_err(|error| {
            eprintln!("{error:#}");
            match error.to_string().contains("no language") {
                true => Sorry("Windows has no language installed for text recognition"),
                false => Sorry("Windows could not read text in this picture"),
            }
        })?;
    let seen: Vec<_> = lines.into_iter().flatten().collect();
    let places: Vec<_> = if paper { seen.clone() } else { Vec::new() };
    let words = seen
        .into_iter()
        .map(|w| layout::Word::seen(dates(w.text), w.x, w.y, w.width, w.height))
        .collect();
    let laid = layout::lay_out(words);
    let mut check = layout::doubt(&laid);
    let mut notes = Vec::new();
    if paper {
        // Without any words, the letters are as high as they usually are at this size.
        let letter = match places.is_empty() {
            true => image.width().max(image.height()) as f32 / 85.0,
            false => laid.body,
        };
        let pieces = unread::find(&image, &places, letter);
        if !pieces.is_empty() && check.is_none() && (!places.is_empty() || ask.notes.is_some()) {
            check = Some(NOT_READ.into());
        }
        if let Some(folder) = ask
            .notes
            .as_ref()
            .filter(|_| unread::are_notes(&pieces, &image))
        {
            let top = places.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            for (i, piece) in pieces.iter().enumerate() {
                let part = unread::cut(&image, *piece, &places)
                    .context("The piece is outside the page")?;
                let name = format!("page-{number}-note-{}.png", i + 1);
                let above = (piece.bottom() as f32) < top + laid.body;
                let picture = save_as(&folder.join(name), 1600, part)?;
                notes.push(Note { picture, above });
            }
        }
    }
    Ok(Looked {
        laid,
        check,
        image,
        notes,
    })
}

/// Windows takes the numbers of a date such as 10/Oct for letters: "IO/Oct".
fn dates(text: String) -> String {
    /// The first three letters in the six languages.
    const MONTHS: &str = "jan feb mar maa mär apr avr abr may mai mei mag jun jui giu jul lug aug \
                          ago aoû sep set oct okt ott out nov dec dez déc dic";
    let number =
        |p: &str| (1..=4).contains(&p.len()) && p.chars().all(|c| "IlO|0123456789".contains(c));
    let month = |p: &str| {
        let start: String = p.to_lowercase().chars().take(3).collect();
        MONTHS.split(' ').any(|m| m == start)
    };
    let parts: Vec<&str> = text.split('/').collect();
    let digits = |p: &str| p.chars().any(|c| c.is_ascii_digit());
    let is_date = (2..=3).contains(&parts.len())
        && parts.iter().any(|p| digits(p) || month(p))
        && parts.iter().all(|p| number(p) || month(p));
    if !is_date {
        return text;
    }
    let right = |p: &&str| match month(p) {
        true => (*p).to_owned(),
        false => p.replace(['I', 'l', '|'], "1").replace('O', "0"),
    };
    parts.iter().map(right).collect::<Vec<_>>().join("/")
}

/// Writes the page as `page-<number>.png`, its longest side at most `longest` (0: as it is).
fn save(folder: &Path, number: u32, longest: u32, image: Bitmap) -> Result<PathBuf> {
    save_as(&folder.join(format!("page-{number}.png")), longest, image)
}

fn save_as(path: &Path, longest: u32, image: Bitmap) -> Result<PathBuf> {
    let (width, height) = (image.width(), image.height());
    let mut image = image::DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(width, height, image.into_pixels())
            .context("The picture has no pixels")?,
    );
    if longest > 0 && width.max(height) > longest {
        image = image.thumbnail(longest, longest);
    }
    image
        .save_with_format(path, ImageFormat::Png)
        .map_err(|_| Sorry("The picture of a page could not be written"))?;
    Ok(path.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_of_a_date_are_numbers() {
        for (seen, meant) in [
            ("IO/Oct", "10/Oct"),
            ("ll/Nov", "11/Nov"),
            ("O3/09/2O19", "03/09/2019"),
            ("I/O", "I/O"),
            ("IT/HR", "IT/HR"),
            ("and/or", "and/or"),
            ("Oil/Oct", "Oil/Oct"),
        ] {
            assert_eq!(super::dates(seen.into()), meant);
        }
    }
}
