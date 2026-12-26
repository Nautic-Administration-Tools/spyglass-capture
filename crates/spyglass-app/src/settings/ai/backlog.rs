//! Captures that were in the folder before Spyglass was asked to read by itself.
use crate::{ai, services::Services};
use spyglass_core::{
    ai::{settings::NewPictures, AiSettings, Asked, Want, Work},
    registry::Problem,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// What the settings ask to happen with this file by itself. Empty: nothing.
fn wanted(file: &Path, settings: &AiSettings) -> Vec<Want> {
    let name = file.to_string_lossy().to_lowercase();
    // A recording that still runs has such a name.
    if name.contains(".recording-") {
        return Vec::new();
    }
    let extension = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    let transcript = |on: bool| on.then_some(Want::Transcript).into_iter().collect();
    match extension.to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => match settings.new_pictures {
            NewPictures::Nothing => Vec::new(),
            NewPictures::Text => vec![Want::Text],
            NewPictures::Everything => vec![Want::Text, Want::Describe],
        },
        "mp4" => transcript(settings.transcribe_video),
        "m4a" => transcript(settings.transcribe_audio),
        _ => Vec::new(),
    }
}

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for item in fs::read_dir(folder).into_iter().flatten().flatten() {
        match item.file_type() {
            Ok(kind) if kind.is_dir() => files(&item.path(), found),
            Ok(kind) if kind.is_file() => found.push(item.path()),
            _ => {}
        }
    }
}

/// Asks for every file in the capture folder that was not read yet, and gives how many. It is work
/// in the background, on this computer only. Call it off the UI thread.
pub fn read_older(services: &Services) -> Result<usize, Problem> {
    let settings = services.settings.get();
    let folder = services.paths.captures(settings.capture_folder.as_deref());
    let mut found = Vec::new();
    files(&folder, &mut found);
    let (queue, results) = (ai::queue(services), ai::results(services));
    let mut count = 0;
    for file in found {
        let want = wanted(&file, &settings.ai);
        if want.is_empty() || results.of(&file).is_some() {
            continue;
        }
        let work = Work {
            file,
            want,
            asked: Asked::Automatic,
            online: Some(false),
            in_history: true,
            ..Work::default()
        };
        queue.add(work).map_err(|e| {
            Problem::new("The request could not be saved.", format!("add older: {e}"))
        })?;
        count += 1;
    }
    if count > 0 {
        ai::start(services).map_err(|why| Problem::new(why, "start the work"))?;
    }
    Ok(count)
}
