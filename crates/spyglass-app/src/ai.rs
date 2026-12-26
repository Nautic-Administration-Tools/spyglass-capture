//! The windows and panels of reading, describing and transcribing. The work itself is done by
//! `spyglass-ai`; the studio only writes jobs and reads what came out.
pub mod download;
pub mod jobs;
pub mod parts;
pub mod rules;
#[cfg(test)]
pub(crate) mod samples;
pub mod system;
pub mod text;
mod watch;
pub mod work;

use crate::services::Services;
use spyglass_core::ai::{AiSettings, Need, Queue, ResultStore, Work};
use spyglass_ui_model::studio::Question;
use std::{path::Path, sync::Arc};
pub(crate) use watch::Watch;

pub fn queue(services: &Services) -> Queue {
    Queue::new(services.paths.ai())
}

pub fn results(services: &Services) -> ResultStore {
    ResultStore::new(services.paths.ai())
}

/// Changes a choice about this subject and saves it at once. The tray program hears of it too,
/// because it watches the folders.
pub fn change_settings(services: &Arc<Services>, change: impl FnOnce(&mut AiSettings)) {
    services.settings.change(|s| change(&mut s.ai));
    let services = services.clone();
    std::thread::spawn(move || {
        // A failure shows in the settings window, which saves again.
        if services.settings.save().is_ok() {
            let _ = (services.resident)(&Question::ReloadSettings);
        }
    });
}

/// Lets the worker start. The job is on the disk already, so a failure loses nothing.
pub fn start(services: &Services) -> Result<(), String> {
    services.ai.start_work().map_err(|_| {
        "The part of Spyglass that does this could not be started. Your request is kept. Install \
         Spyglass again if this stays."
            .to_owned()
    })
}

/// Adds the work and starts it. Call it off the UI thread.
pub fn add(services: &Services, work: Work) -> Result<String, String> {
    let id = queue(services)
        .add(work)
        .map_err(|e| format!("The request could not be saved: {e}."))?;
    start(services)?;
    Ok(id)
}

/// "671 MB", "3.0 GB"
pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    match mb {
        m if m >= 1000.0 => format!("{:.1} GB", m / 1000.0),
        m if m >= 1.0 => format!("{m:.0} MB"),
        m => format!("{:.0} KB", m * 1000.0),
    }
}

/// Why something waits, as a sentence.
pub fn waiting_sentence(need: &Need) -> String {
    let memory = |mb: u64| size(mb * 1_000_000);
    match need {
        Need::Download { bytes, .. } => {
            format!("Waiting: a download of {} is needed", size(*bytes))
        }
        Need::Memory { needed_mb, .. } => {
            format!(
                "Waiting: not enough free memory (needs {})",
                memory(*needed_mb)
            )
        }
        Need::Battery => "Paused: on battery".into(),
        Need::Recording => "Paused while you record a video".into(),
    }
}

/// "about 6 minutes left"
pub fn left_text(seconds: u32) -> String {
    match seconds {
        0..=59 => "less than a minute left".into(),
        60..=89 => "about 1 minute left".into(),
        s if s < 5400 => format!("about {} minutes left", (s + 30) / 60),
        s => format!("about {} hours left", (s + 1800) / 3600),
    }
}

/// The file name, for lists.
pub fn file_name(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    name.to_string_lossy().into_owned()
}
