//! Brings in a picture from a file or the clipboard, as a capture of its own. The file it came
//! from is only read.
use crate::{picture, services::Services};
use spyglass_core::{
    history::{History, Kind, NewEntry},
    log,
    registry::Problem,
};
use spyglass_render::{codec, Format};
use std::path::{Path, PathBuf};

/// The endings that the dialog offers.
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

pub enum Source {
    File(PathBuf),
    Clipboard,
}

/// The capture to open, and what to say when it is not in the usual folder.
pub type Imported = (PathBuf, Option<String>);

pub fn import(services: &Services, source: Source) -> Result<Imported, Problem> {
    let settings = services.settings.get();
    let folder = services.paths.captures(settings.capture_folder.as_deref());
    let (stem, extension, bytes, image) = match source {
        Source::File(file) => {
            let bytes = std::fs::read(&file).map_err(|e| {
                let text = format!("The file {} cannot be opened.", file.display());
                Problem::new(text, e.to_string())
            })?;
            let image = codec::decode(&bytes)?;
            // What is already a capture is opened where it is.
            if is_inside(&file, &folder) || is_inside(&file, &services.paths.rescued_captures()) {
                return Ok((file, None));
            }
            // The type comes from the content. Other kinds are kept as PNG.
            let (extension, bytes) = match () {
                _ if bytes.starts_with(b"\x89PNG") => ("png", bytes),
                _ if bytes.starts_with(&[0xff, 0xd8]) => ("jpg", bytes),
                _ if bytes.get(8..12) == Some(b"WEBP") => ("webp", bytes),
                _ => ("png", codec::encode(&image, Format::PngSmall)?),
            };
            (picture::stem(&file), extension, bytes, image)
        }
        Source::Clipboard => {
            let image = services.clipboard.image().map_err(|e| {
                let text = "The clipboard is in use by another program. Try again.";
                Problem::new(text, format!("{e:#}"))
            })?;
            let image = image.ok_or_else(|| {
                Problem::new("There is no picture to paste. Copy one first.", "no image")
            })?;
            let bytes = codec::encode(&image, Format::PngSmall)?;
            ("Pasted picture".to_owned(), "png", bytes, image)
        }
    };
    let saved = services
        .library
        .save_original(&folder, &stem, extension, &bytes)?;
    let entry = NewEntry {
        path: saved.path.clone(),
        time_ms: (services.now_ms)(),
        kind: Kind::Image,
        width: image.width(),
        height: image.height(),
        app: String::new(),
        window_title: picture::stem(&saved.path),
    };
    // The picture itself is safe. Only the history would not list it.
    if let Err(e) = History::open(&services.paths.history_file()).and_then(|h| h.add(&entry)) {
        log::failed("Adding an opened picture to the history", e);
    }
    services.captures_changed();
    Ok((saved.path, saved.problem.map(|problem| problem.message)))
}

fn is_inside(file: &Path, folder: &Path) -> bool {
    match (file.canonicalize(), folder.canonicalize()) {
        (Ok(file), Ok(folder)) => file.starts_with(folder),
        _ => false,
    }
}
