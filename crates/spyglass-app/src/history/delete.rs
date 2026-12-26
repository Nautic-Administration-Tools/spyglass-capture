//! The question before a capture goes to the recycle bin.
use super::{details, librarian::Order, Done, HistoryPage};
use crate::{
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::Context;
use spyglass_core::{
    history::{CaptureFile, Entry, History, Kind},
    log,
    registry::Problem,
};
use spyglass_platform::RecycleError;
use spyglass_ui_model::icons::Icon;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct Deleting {
    entry: Entry,
    /// Why the recycle bin does not take the file. Then the user decides again.
    no_bin: Option<String>,
}

impl Deleting {
    pub fn new(entry: Entry) -> Self {
        let no_bin = None;
        Self { entry, no_bin }
    }

    pub fn for_good(entry: Entry, why: String) -> Self {
        let no_bin = Some(why);
        Self { entry, no_bin }
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Recycle,
    OnlyEntry,
    /// With the files of the separate sources.
    RecycleAll,
    ForGood,
    /// The entry and the transcript. There is no file.
    Transcript,
    Cancel,
}

impl HistoryPage {
    pub(super) fn ask_delete(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(Deleting { entry, no_bin }) = self.deleting.clone() else {
            return;
        };
        let audio = entry.kind == Kind::Audio;
        let transcript = entry.kind == Kind::Transcript;
        let title = match (&no_bin, audio) {
            _ if transcript => "Delete this transcript?",
            (None, false) => "Delete this capture?",
            (None, true) => "Delete this recording?",
            (Some(_), false) => "Delete this capture for good?",
            (Some(_), true) => "Delete this recording for good?",
        };
        let separate = details::separate_files(&entry);
        let text = match &no_bin {
            _ if transcript => {
                "The audio file is already gone. The transcript is deleted for good.".to_owned()
            }
            _ if self.is_missing(&entry) => {
                "Its file is already gone. Only the entry is left.".to_owned()
            }
            None => "The file goes to the recycle bin, so you can still get it back.".to_owned(),
            Some(why) => {
                format!("{why} You can keep the file. If you delete it, you cannot get it back.")
            }
        };
        let text = match &separate {
            Some(folder) => {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                format!("{text} The separate files of each source stay in the folder “{name}”.")
            }
            None => text,
        };
        // The first one is the main button and has the keyboard. Enter does nothing final.
        let only_entry = (Choice::OnlyEntry, Icon::Check, "Remove from history only");
        let buttons = match &no_bin {
            _ if transcript => {
                vec![(Choice::Transcript, Icon::Delete, "Delete transcript")]
            }
            _ if self.is_missing(&entry) => {
                vec![(Choice::OnlyEntry, Icon::Check, "Remove from history")]
            }
            None => vec![
                (Choice::Recycle, Icon::Delete, "Move to the recycle bin"),
                only_entry,
            ],
            Some(_) => vec![
                only_entry,
                (Choice::ForGood, Icon::Delete, "Delete for good"),
            ],
        };
        let mut buttons = buttons;
        if separate.is_some() && no_bin.is_none() && !self.is_missing(&entry) {
            let both = "Move it and the separate files to the recycle bin";
            buttons.insert(1, (Choice::RecycleAll, Icon::Delete, both));
        }
        // Another name for the second question, so that it takes the keyboard again.
        let id = no_bin.as_ref().map_or("delete", |_| "delete for good");
        let (choice, closed) = controls::dialog(ctx, id, title, |ui| {
            controls::text(ui, &details::name(&entry));
            ui.add_space(4.0);
            controls::muted(ui, &text);
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                for (i, (what, icon, label)) in buttons.into_iter().enumerate() {
                    let look = if i == 0 { Look::Main } else { Look::Outlined };
                    let button = Action::new(icon, label).look(look).show(ui);
                    if i == 0 && !transcript {
                        controls::start_here(&button);
                    }
                    if button.clicked() {
                        choice = Some(what);
                    }
                }
                let cancel = Action::new(Icon::Close, "Cancel").show(ui);
                if transcript {
                    controls::start_here(&cancel);
                }
                if cancel.clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
            choice
        });
        if choice.is_none() && !closed {
            return;
        }
        // Only a file that goes is watched for, so that the editor can let it go.
        if !matches!(
            choice,
            Some(Choice::Recycle | Choice::RecycleAll | Choice::ForGood)
        ) {
            self.strip.forget_question();
        }
        match choice {
            Some(Choice::Recycle) => self.recycle(ctx, services, entry, None),
            Some(Choice::RecycleAll) => self.recycle(ctx, services, entry, separate),
            Some(Choice::OnlyEntry) => self.ask(Order::Delete(entry.id, CaptureFile::Keep)),
            Some(Choice::ForGood) => self.ask(Order::Delete(entry.id, CaptureFile::Delete)),
            Some(Choice::Transcript) => {
                self.strip.gone(entry.path);
                self.ask(Order::Delete(entry.id, CaptureFile::Keep));
            }
            Some(Choice::Cancel) | None => {}
        }
        self.deleting = None;
        controls::keep_focus_here(ctx);
        self.grid.focus_again();
    }

    /// The entry goes only after the file did, so a failure loses nothing.
    fn recycle(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        entry: Entry,
        separate: Option<PathBuf>,
    ) {
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| match services.desktop.recycle(&entry.path) {
            Ok(()) => {
                // Here and not in the window, which can be closed by now.
                History::open(&services.paths.history_file())?.remove(
                    &[entry.id],
                    CaptureFile::Keep,
                    &crate::ai::results(&services),
                )?;
                if let Some(folder) = separate {
                    recycle_folder(&services, &folder)?;
                }
                Ok(Done::Recycled)
            }
            Err(RecycleError::NotPossible(why)) => Ok(Done::NoBin(Box::new(entry), why)),
            Err(e) => {
                log::failed("Moving a capture to the recycle bin", &e);
                let text = format!("{e} The capture is still in its place.");
                Err(Problem::new(text, "the recycle bin"))
            }
        });
        self.recycling.push(work);
    }
}

/// The recycle bin takes single files. The folder goes only when nothing is left in it.
pub(super) fn recycle_folder(services: &Services, folder: &Path) -> Result<(), Problem> {
    let stays = |detail: String| {
        let text = format!(
            "The recording is in the recycle bin, but not all separate files are. They are in {}.",
            folder.display()
        );
        Problem::new(text, detail)
    };
    let files = std::fs::read_dir(folder).map_err(|e| stays(e.to_string()))?;
    for file in files {
        let file = file.map_err(|e| stays(e.to_string()))?;
        services
            .desktop
            .recycle(&file.path())
            .map_err(|e| stays(e.to_string()))?;
    }
    std::fs::remove_dir(folder).map_err(|e| stays(e.to_string()))
}
