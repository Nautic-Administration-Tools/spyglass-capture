//! Writes the finished picture: as another file, over the capture itself, or as a new capture.
use super::Done;
use crate::{
    ai, overwrite,
    picture::{self, Finished},
    recovery::is_same,
    services::Services,
};
use spyglass_core::{
    ai::{Shown, State},
    document::{Document, Shape},
    files,
    history::{History, Kind, NewEntry},
    library::Edit,
    log,
    registry::Problem,
    Bitmap,
};
use spyglass_render::{codec, Format};
use std::path::{Path, PathBuf};

/// The formats of "Save as". The first is offered first.
const FORMATS: &[(&str, &[&str])] = &[
    ("PNG picture", &["png"]),
    ("JPEG picture", &["jpg", "jpeg"]),
    ("WebP picture", &["webp"]),
];

pub(super) fn save_as(
    services: &Services,
    finished: &Finished,
    edit: &Edit,
) -> Result<Done, Problem> {
    let name = format!("{} edited.png", finished.name);
    let start = finished.original.with_file_name(name);
    let chosen = services
        .desktop
        .choose_new_file("Save the picture as", &start, FORMATS)
        .map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
    let Some(mut file) = chosen else {
        return Ok(Done::Nothing);
    };
    let extension = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let format = match extension.as_str() {
        known if format_of(known, services).is_some() => {
            format_of(known, services).unwrap_or(Format::PngSmall)
        }
        _ => {
            // Adding an ending makes another name, and the dialog did not ask about that one.
            let mut name = file.file_name().unwrap_or_default().to_owned();
            name.push(".png");
            file.set_file_name(name);
            if file.exists() {
                return Err(Problem::new(
                    format!(
                        "There is already a file {}. Choose another name.",
                        file.display()
                    ),
                    "the name without an ending was free",
                ));
            }
            Format::PngSmall
        }
    };
    // The dialog asked whether it may be replaced.
    if is_same(&file, &finished.original) {
        return overwrite(services, finished, edit);
    }
    let bytes = codec::encode(&finished.image, format)?;
    files::write_atomic(&file, &bytes).map_err(|e| {
        let text = format!(
            "The picture could not be saved as {}. Your capture and edits are safe. Choose another folder.",
            file.display()
        );
        Problem::new(text, e.to_string())
    })?;
    Ok(Done::Said(format!("Saved as {}", file.display())))
}

/// Keeps the result of an effect as a capture of its own, beside the original. The text says when
/// that folder failed and the capture is elsewhere.
pub(super) fn save_new(
    services: &Services,
    original: &Path,
    image: &Bitmap,
) -> Result<(PathBuf, Option<String>), Problem> {
    let bytes = codec::encode(image, Format::PngSmall)?;
    let saved = services.library.save_edited(original, "png", &bytes)?;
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
    match History::open(&services.paths.history_file()).and_then(|h| h.add(&entry)) {
        Ok(_) => {
            services.edits_changed();
            services.captures_changed();
        }
        Err(e) => log::failed("Adding a new capture to the history", e),
    }
    Ok((saved.path, saved.problem.map(|problem| problem.message)))
}

fn format_of(extension: &str, services: &Services) -> Option<Format> {
    Some(match extension {
        "jpg" | "jpeg" => Format::Jpeg {
            quality: services.settings.get().advanced.jpeg_quality,
        },
        "webp" => Format::WebP,
        "png" => Format::PngSmall,
        _ => return None,
    })
}

/// Something of the old picture can no longer be seen.
fn takes_away(document: &Document) -> bool {
    let covers = |shape: &Shape| matches!(shape, Shape::Redact { .. });
    document.crop.is_some() || document.annotations.iter().any(|a| covers(&a.shape))
}

/// Puts the finished picture in the place of the capture. The version before goes to the recycle
/// bin with its edits, so that both come back when the user restores it.
pub(super) fn overwrite(
    services: &Services,
    finished: &Finished,
    edit: &Edit,
) -> Result<Done, Problem> {
    let file = &finished.original;
    if picture::is_untouched(&edit.document) {
        return Ok(Done::Said(
            "Nothing changed, so there is nothing to overwrite.".into(),
        ));
    }
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    let format = format_of(&extension.to_lowercase(), services).ok_or_else(|| {
        let text = "Spyglass cannot write this kind of picture. Choose Save as.";
        Problem::new(text, "the ending of the file")
    })?;
    overwrite::is_free(services, file, &[State::Running])?;
    // The edits of this moment, before they are linked to the version before.
    services.saver.flush();
    let bytes = codec::encode(&finished.image, format)?;
    let kept = files::write_over(file, &bytes).map_err(|e| {
        let why = files::reason(&e).unwrap_or("Another program may be using the file");
        let text = format!("The capture was not overwritten. {why}. It is unchanged.");
        Problem::new(text, e.to_string())
    })?;
    if let Err(problem) = services.library.moved(edit, &kept) {
        log::failed("Linking edits to the version before", problem);
    }
    let less = takes_away(&edit.document);
    if let Err(e) = keep_reading(services, file, less) {
        log::failed("Changing what was read in an overwritten capture", e);
    }
    let size = (finished.image.width(), finished.image.height());
    overwrite::tell_history(services, file, Some(size), less);
    let mut text = format!("Saved. {}", overwrite::put_away(services, &kept));
    if less {
        text.push_str(" It still shows what you hid or cut off.");
    }
    services.edits_changed();
    services.captures_changed();
    Ok(Done::Replaced(text))
}

/// What was read stays with the picture, unless a part of the picture is gone: the text could still
/// tell what is under a cover. Then only the tags and the category of the user stay.
fn keep_reading(services: &Services, file: &Path, less: bool) -> std::io::Result<()> {
    let store = ai::results(services);
    let Some(old) = store.of(file) else {
        return Ok(());
    };
    if less && old.corrected.is_none() {
        return store.delete(&old.id);
    }
    let change = |result: &mut spyglass_core::ai::Reading| {
        // It is about the new picture from now on.
        result.sha256.clear();
        if !less {
            return;
        }
        let own = result.corrected.take().unwrap_or_default();
        result.corrected = Some(Shown {
            category: own.category,
            tags: own.tags,
            ..Shown::default()
        });
        result.found = Shown::default();
        result.checks.clear();
    };
    store.change(&old.id, change).map(drop)
}
