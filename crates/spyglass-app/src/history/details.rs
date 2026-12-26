//! The chosen capture: what it is and what you can do with it.
use super::{dates, Act, HistoryPage};
use crate::{
    picture::stem,
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
};
use eframe::egui::Ui;
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::{commands::CommandId, icons::Icon};
use std::path::{Path, PathBuf};

pub fn name(entry: &Entry) -> String {
    match entry.window_title.trim() {
        "" => stem(&entry.path),
        title => title.into(),
    }
}

pub fn facts(entry: &Entry, services: &Services, edited: bool) -> String {
    let when = dates::text(entry.time_ms, (services.now_ms)(), services.local_minutes);
    let mut facts = vec![when];
    match entry.kind {
        Kind::Audio => facts.push("Audio recording".into()),
        Kind::Video => facts.push("Video".into()),
        Kind::Animation => facts.push("Animation".into()),
        Kind::Document => facts.push("Document".into()),
        Kind::Transcript => facts.push("Transcript, without the audio file".into()),
        Kind::Image => {}
    }
    if entry.kind != Kind::Audio && entry.width > 0 {
        facts.push(format!("{} × {}", entry.width, entry.height));
    }
    if entry.bytes > 0 {
        facts.push(dates::file_size(entry.bytes));
    }
    if !entry.app.trim().is_empty() {
        facts.push(entry.app.clone());
    }
    if edited {
        // Somebody may send the file, because it looks safe here.
        facts.insert(0, EDITED.into());
    }
    if let Some(folder) = separate_files(entry) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        facts.push(format!("Separate files in “{name}”"));
    }
    facts.join("  ·  ")
}

/// The folder beside an audio recording with one file for each source, when it is there.
pub fn separate_files(entry: &Entry) -> Option<PathBuf> {
    if entry.kind != Kind::Audio {
        return None;
    }
    let folder = sources_folder(&entry.path);
    folder.is_dir().then_some(folder)
}

pub fn sources_folder(file: &Path) -> PathBuf {
    file.with_file_name(format!("{} sources", stem(file)))
}

const EDITED: &str = "Edited. The original file still shows everything";

/// Actions with their labels, in the order of the panel after a capture. The first is the main one.
fn offers(
    entry: &Entry,
    missing: bool,
    edited: bool,
    renamed: bool,
) -> Vec<(Act, Icon, &'static str)> {
    let label = |id| {
        let command = spyglass_ui_model::commands::get(id);
        (command.icon, command.label)
    };
    let mut all = Vec::new();
    let mut add = |act, (icon, label)| all.push((act, icon, label));
    if entry.kind == Kind::Transcript {
        add(Act::Edit, (Icon::Edit, "Show in editor"));
    } else if missing {
        add(Act::Find, (Icon::Folder, "Show where it is now"));
    } else {
        if entry.kind == Kind::Video {
            add(Act::Edit, (Icon::Edit, "Open"));
        }
        if entry.kind == Kind::Document {
            add(Act::Edit, (Icon::Play, "Open"));
        }
        if entry.kind == Kind::Image {
            add(Act::Copy, label(CommandId::Copy));
            add(Act::Edit, label(CommandId::Edit));
            add(Act::Share, label(CommandId::Share));
        }
        if matches!(entry.kind, Kind::Video | Kind::Audio | Kind::Document) {
            add(Act::Edit, (Icon::Edit, "Show in editor"));
        }
        let show = match edited {
            true => "Show original file",
            false => "Show in folder",
        };
        if entry.kind == Kind::Audio {
            add(Act::Play, (Icon::Play, "Play"));
        }
        add(Act::ShowInFolder, (Icon::Folder, show));
        if matches!(entry.kind, Kind::Image | Kind::Document) {
            add(Act::Text, (Icon::CaptureText, "Text and tags"));
        }
        if renamed {
            add(Act::UndoName, (Icon::TryAgain, "Undo name"));
        }
        if entry.kind == Kind::Audio {
            add(Act::CopyFile, (Icon::Copy, "Copy file"));
        }
        // What was read may have no lines. The deleting refuses that.
        if entry.kind == Kind::Audio && entry.read.is_some() {
            add(Act::DeleteSound, (Icon::Delete, "Delete audio file"));
        }
    }
    if entry.link.is_some() {
        add(Act::CopyLink, (Icon::Link, "Copy link"));
    }
    // Not "Pin": after a capture, that keeps the picture on top of other windows.
    let pin = match entry.pinned {
        true => "Remove from favourites",
        false => "Add to favourites",
    };
    add(Act::Pin, (Icon::Pin, pin));
    match entry.kind {
        Kind::Document => add(Act::Delete, (Icon::Close, "Remove from history")),
        _ => add(Act::Delete, (Icon::Delete, "Delete")),
    }
    all
}

pub fn menu(ui: &mut Ui, entry: &Entry, missing: bool, edited: bool, renamed: bool) -> Option<Act> {
    let mut act = None;
    for (offer, icon, label) in offers(entry, missing, edited, renamed) {
        let item = Action::new(icon, label).look(Look::Quiet);
        if item.show(ui).clicked() {
            act = Some(offer);
            ui.close();
        }
    }
    act
}

impl HistoryPage {
    pub(super) fn details(&mut self, ui: &mut Ui, services: &Services) -> Option<Act> {
        let notice = self.notice.text(ui.ctx());
        let spoken = notice.is_some();
        let Some(entry) = self.selected_entry().cloned() else {
            let count = match self.total {
                None => String::new(),
                Some(0) => "No captures".into(),
                Some(1) => "1 capture".into(),
                Some(n) => format!(
                    "{} captures. Choose one to see what you can do.",
                    grouped(n)
                ),
            };
            let text = controls::muted(ui, notice.as_deref().unwrap_or(&count));
            if spoken {
                controls::announce(&text);
            }
            return None;
        };
        let missing = self.is_missing(&entry);
        let edited = self.is_edited(entry.id);
        let mut act = None;
        controls::one_line(ui, &name(&entry), true);
        match notice {
            Some(notice) => controls::announce(&controls::one_line(ui, &notice, false)),
            None if missing => {
                let text = format!(
                    "The file was moved, renamed or deleted. It was {}",
                    entry.path.display()
                );
                controls::one_line(ui, &text, false);
            }
            None => drop(controls::one_line(
                ui,
                &facts(&entry, services, edited),
                false,
            )),
        }
        if let Some(read) = entry
            .read
            .as_ref()
            .filter(|r| !r.tags.is_empty() || r.check)
        {
            let mut line = Vec::new();
            if read.check {
                line.push("Please check this".to_owned());
            }
            if !read.category.is_empty() {
                line.push(read.category.clone());
            }
            if !read.tags.is_empty() {
                line.push(format!("Tags: {}", read.tags.join(", ")));
            }
            controls::one_line(ui, &line.join("  ·  "), false);
        }
        let renamed = self.is_renamed(entry.id) && entry.kind != Kind::Transcript;
        ui.horizontal_wrapped(|ui| {
            let offered = offers(&entry, missing, edited, renamed);
            for (i, (offer, icon, label)) in offered.into_iter().enumerate() {
                let look = if i == 0 { Look::Main } else { Look::Outlined };
                let button = Action::new(icon, label).look(look).show(ui);
                let button = match offer {
                    Act::Pin => {
                        button.on_hover_text("Choose Favourites at the top to see only these.")
                    }
                    Act::ShowInFolder if edited => button.on_hover_text(
                        "This file is without your edits. Use Copy, Share or Edit and then Save as.",
                    ),
                    _ => button,
                };
                if button.clicked() {
                    act = Some(offer);
                }
            }
        });
        act
    }
}

/// 10000 as "10,000".
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn large_numbers_can_be_read() {
        let texts = [0, 999, 1_000, 10_000, 1_234_567].map(super::grouped);
        assert_eq!(texts, ["0", "999", "1,000", "10,000", "1,234,567"]);
    }
}
