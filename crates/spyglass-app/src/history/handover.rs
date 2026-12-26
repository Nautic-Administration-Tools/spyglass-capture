//! What leaves the history for other programs: the clipboard, and the link of a shared capture.
use crate::{picture::Finished, services::Services};
use spyglass_core::{
    history::{History, HistoryError, Query},
    inbox::Inbox,
    registry::{Problem, Shared},
};
use std::path::Path;

pub fn copy_image(services: &Services, picture: &Finished) -> Result<(), Problem> {
    let copied = services.clipboard.set_image(&picture.image);
    copied.map_err(|e| {
        let text = "The clipboard is in use by another program. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

pub fn copy_file(services: &Services, file: &Path) -> Result<(), Problem> {
    let copied = services.clipboard.set_file(file);
    copied.map_err(|e| {
        let text = "The file could not be copied. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

pub fn copy_text(services: &Services, text: &str) -> Result<(), Problem> {
    let copied = services.clipboard.set_text(text);
    copied.map_err(|e| {
        let text = "The clipboard is in use by another program. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

/// Remembers the link of a shared capture. A capture that is not in the history is no problem.
/// One that was just taken can still wait in the inbox.
pub fn note_link(services: &Services, file: &Path, shared: &Shared) -> Result<(), HistoryError> {
    let history = History::open(&services.paths.history_file())?;
    history.take_in(&Inbox::new(services.paths.inbox()))?;
    history.take_in_results(&crate::ai::results(services))?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let query = Query {
        text: name.into_owned(),
        ..Query::default()
    };
    let found = history.page(&query, 0, 200)?;
    for entry in found.entries.iter().filter(|e| e.path == file) {
        let (link, delete) = (shared.link.as_deref(), shared.delete_link.as_deref());
        history.set_shared(entry.id, link, delete)?;
    }
    services.edits_changed();
    Ok(())
}
