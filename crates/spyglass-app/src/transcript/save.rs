//! The transcript as a file for people and other programs.
use super::Transcript;
use crate::{desktop::Filter, services::Services};
use eframe::egui::Context;
use spyglass_core::{
    ai::{Format, Reading, Segment, Subtitles},
    files,
    registry::Problem,
};
use std::{path::Path, sync::Arc};

const KINDS: &[Filter] = &[
    ("Text", &["txt"]),
    ("Markdown", &["md"]),
    ("Subtitles (SRT)", &["srt"]),
    ("Web subtitles (VTT)", &["vtt"]),
    ("JSON", &["json"]),
    ("XML", &["xml"]),
];

/// What goes in the file, by its ending.
fn written(mut result: Reading, segments: Vec<Segment>, to: &Path) -> String {
    let ending = to.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let ending = ending.to_ascii_lowercase();
    if let Some(kind) = Subtitles::ALL.iter().find(|s| s.extension() == ending) {
        return kind.write(&segments);
    }
    let mut shown = result.shown().clone();
    shown.segments = segments;
    result.corrected = Some(shown);
    let format = Format::ALL.iter().find(|f| f.extension() == ending);
    format.copied().unwrap_or_default().write(&result)
}

impl Transcript {
    pub(super) fn save_as(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        result: Reading,
        segments: Vec<Segment>,
    ) {
        if self.exporting.is_running() {
            return;
        }
        let (services, start) = (services.clone(), self.file.with_extension("txt"));
        self.exporting.start(ctx, move |_| {
            let dialog = services
                .desktop
                .choose_new_file("Save transcript as", &start, KINDS);
            let failed = |why: String| Problem::new("The transcript could not be saved.", why);
            let Some(to) = dialog.map_err(|e| failed(format!("{e:#}")))? else {
                return Ok(None);
            };
            let text = written(result, segments, &to);
            files::write_atomic(&to, text.as_bytes()).map_err(|e| failed(e.to_string()))?;
            Ok(Some(format!("Saved as {}", crate::ai::file_name(&to))))
        });
    }
}
