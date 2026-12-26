//! Deleting many captures at once: the chosen ones, all that are older than some months, or the
//! audio files that have a transcript.
use super::{
    dates, details,
    librarian::Order,
    sound::{delete_sound, Outcome},
    Done, HistoryPage,
};
use crate::{
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::{self, Context};
use spyglass_core::{
    history::{is_gone, CaptureFile, History, Kind, Old},
    log,
    registry::Problem,
};
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

/// A year and a half.
const MONTHS: u32 = 18;
const MONTH_MS: i64 = 2_629_800_000;
/// Entries that leave the history in one step.
const STEP: usize = 50;

/// What "Clean up..." takes away.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Clean {
    Old,
    Sound,
}

pub(super) enum Bulk {
    Chosen(Vec<Old>),
    CleanUp {
        what: Clean,
        months: u32,
        /// The time that was asked about last.
        asked: Option<i64>,
        old: Option<Vec<Old>>,
        /// The recordings with a transcript were asked for.
        sound_asked: bool,
        sound: Option<Vec<Old>>,
    },
}

#[derive(Clone, Copy)]
enum Choice {
    Recycle,
    OnlyEntries,
    OnlySound,
    Cancel,
}

fn files(count: usize) -> String {
    match count {
        1 => "1 audio file".into(),
        n => format!("{n} audio files"),
    }
}

/// What to say after the audio files of many recordings went.
pub(super) fn sounds_said(gone: usize, without: usize) -> String {
    let mut said = match gone {
        0 => "No audio file was deleted.".into(),
        1 => "1 audio file is in the recycle bin. Its transcript is still here.".into(),
        n => format!("{n} audio files are in the recycle bin. Their transcripts are still here."),
    };
    match without {
        0 => {}
        1 => said += " 1 recording kept its audio file because it has no transcript.",
        n => said += &format!(" {n} recordings kept their audio files: they have no transcript."),
    }
    said
}

impl HistoryPage {
    pub(super) fn delete_chosen(&mut self) {
        let chosen = self.reading.marked.values().map(|e| Old {
            id: e.id,
            path: e.path.clone(),
            kind: e.kind,
            bytes: e.bytes,
        });
        self.bulk = Some(Bulk::Chosen(chosen.collect()));
    }

    pub(super) fn clean_up(&mut self) {
        self.bulk = Some(Bulk::CleanUp {
            what: Clean::Old,
            months: MONTHS,
            asked: None,
            old: None,
            sound_asked: false,
            sound: None,
        });
    }

    pub(super) fn hear_older(&mut self, time_ms: i64, found: Vec<Old>) {
        if let Some(Bulk::CleanUp { asked, old, .. }) = &mut self.bulk {
            if *asked == Some(time_ms) {
                *old = Some(found);
            }
        }
    }

    pub(super) fn hear_with_transcript(&mut self, found: Vec<Old>) {
        if let Some(Bulk::CleanUp { sound, .. }) = &mut self.bulk {
            *sound = Some(found);
        }
    }

    pub(super) fn ask_bulk(&mut self, ctx: &Context, services: &Arc<Services>) {
        let now = (services.now_ms)();
        let Some(mut bulk) = self.bulk.take() else {
            return;
        };
        if let Bulk::CleanUp {
            what,
            months,
            asked,
            old,
            sound_asked,
            ..
        } = &mut bulk
        {
            // Rounded, so that the same question is not asked in every pass.
            let time = now - now.rem_euclid(3_600_000) - i64::from(*months) * MONTH_MS;
            if *asked != Some(time) {
                (*asked, *old) = (Some(time), None);
                self.ask(Order::Older(time));
            }
            if *what == Clean::Sound && !std::mem::replace(sound_asked, true) {
                self.ask(Order::WithTranscript);
            }
        }
        let title = match &bulk {
            Bulk::Chosen(all) => format!("Delete {} captures?", all.len()),
            Bulk::CleanUp {
                what: Clean::Old, ..
            } => "Delete old captures?".to_owned(),
            Bulk::CleanUp { .. } => "Delete audio files?".to_owned(),
        };
        let (choice, closed) = controls::dialog(ctx, "delete many", &title, |ui| {
            // How many there are to delete, and whether only audio files go.
            let (count, only_sound) = match &mut bulk {
                Bulk::Chosen(all) => (Some(all.len()), false),
                Bulk::CleanUp {
                    what,
                    months,
                    old,
                    sound,
                    ..
                } => {
                    let choices = [
                        (Clean::Old, "Old captures"),
                        (Clean::Sound, "Audio with a transcript"),
                    ];
                    controls::choices(ui, "Clean up", what, &choices);
                    ui.add_space(4.0);
                    match what {
                        Clean::Old => {
                            ui.horizontal(|ui| {
                                controls::text(ui, "Older than");
                                let field = egui::DragValue::new(months)
                                    .range(1..=600)
                                    .suffix(" months");
                                ui.add(field);
                            });
                            let count = old.as_ref().map(Vec::len);
                            match count {
                                None => controls::muted(ui, "Counting..."),
                                Some(1) => controls::text(ui, "1 capture. Favourites stay."),
                                Some(n) => {
                                    controls::text(ui, &format!("{n} captures. Favourites stay."))
                                }
                            };
                            (count, false)
                        }
                        Clean::Sound => {
                            match sound.as_deref() {
                                None => controls::muted(ui, "Counting..."),
                                Some([]) => controls::text(
                                    ui,
                                    "No audio file with a transcript. Favourites keep their audio.",
                                ),
                                Some(all) => {
                                    let size = dates::file_size(all.iter().map(|o| o.bytes).sum());
                                    let stays = match all.len() {
                                        1 => "Its transcript stays.",
                                        _ => "Their transcripts stay.",
                                    };
                                    let text = format!(
                                        "{}, {size}. {stays} Favourites keep their audio.",
                                        files(all.len())
                                    );
                                    controls::text(ui, &text)
                                }
                            };
                            (sound.as_ref().map(Vec::len), true)
                        }
                    }
                }
            };
            let all: &[Old] = match &bulk {
                Bulk::Chosen(all) => all,
                Bulk::CleanUp { old, .. } => old.as_deref().unwrap_or_default(),
            };
            let with_sound =
                matches!(bulk, Bulk::Chosen(_)) && all.iter().any(|o| o.kind == Kind::Audio);
            ui.add_space(4.0);
            let text = match only_sound {
                true => {
                    "The audio files go to the recycle bin, with the separate files of their \
                     sources. The transcripts, the tags and the names stay."
                }
                false => {
                    "Text and tags that were read from them are deleted too. Documents and \
                     separate files of recordings always stay where they are."
                }
            };
            controls::muted(ui, text);
            if !only_sound && all.iter().any(|o| o.kind == Kind::Transcript) {
                controls::muted(ui, "Transcripts without audio are deleted for good.");
            }
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                let mut focused = false;
                // Cancel has the keyboard: Enter does nothing final.
                if count.is_some_and(|n| n > 0) {
                    let label = match only_sound {
                        true => "Delete the audio files",
                        false => "Move the files to the recycle bin",
                    };
                    let bin = Action::new(Icon::Delete, label);
                    let bin = bin.look(Look::Main).show(ui);
                    focused |= bin.has_focus();
                    if bin.clicked() {
                        choice = Some(Choice::Recycle);
                    }
                    if with_sound {
                        let sound = Action::new(Icon::RecordAudio, "Delete only the audio files");
                        let sound = sound.show(ui);
                        focused |= sound.has_focus();
                        if sound.clicked() {
                            choice = Some(Choice::OnlySound);
                        }
                    }
                    if !only_sound {
                        let only = Action::new(Icon::Check, "Remove from history only").show(ui);
                        focused |= only.has_focus();
                        if only.clicked() {
                            choice = Some(Choice::OnlyEntries);
                        }
                    }
                }
                let cancel = Action::new(Icon::Close, "Cancel").show(ui);
                controls::start_here(&cancel);
                // Buttons that come later can take the place, and the keyboard, of Cancel.
                let shown = (count.is_some_and(|n| n > 0), only_sound);
                let id = egui::Id::unique("delete many buttons");
                let before = ui.data_mut(|d| {
                    let before = d.get_temp::<(bool, bool)>(id);
                    d.insert_temp(id, shown);
                    before
                });
                if focused && before != Some(shown) {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
            choice
        });
        let choice = match choice {
            None if !closed => {
                self.bulk = Some(bulk);
                return;
            }
            other => other.unwrap_or(Choice::Cancel),
        };
        let (all, only_sound) = match bulk {
            Bulk::Chosen(all) => (all, matches!(choice, Choice::OnlySound)),
            Bulk::CleanUp {
                what: Clean::Old,
                old,
                ..
            } => (old.unwrap_or_default(), false),
            Bulk::CleanUp { sound, .. } => (sound.unwrap_or_default(), true),
        };
        match choice {
            Choice::Cancel => {}
            _ if only_sound => self.start_sounds(ctx, services, all),
            Choice::OnlyEntries => self.start_bulk(ctx, services, all, false),
            _ => self.start_bulk(ctx, services, all, true),
        }
        controls::keep_focus_here(ctx);
        self.grid.focus_again();
    }

    /// The audio files of the recordings among these. One that cannot go is kept and counted.
    fn start_sounds(&mut self, ctx: &Context, services: &Arc<Services>, all: Vec<Old>) {
        self.reading.marked.clear();
        self.selected = None;
        self.trouble = None;
        self.strip.forget_question();
        self.notice.set("Deleting...");
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| {
            let (mut gone, mut without, mut kept) = (0, 0, 0);
            for old in all.iter().filter(|o| o.kind == Kind::Audio) {
                let folder = details::sources_folder(&old.path);
                let folder = folder.is_dir().then_some(folder);
                match delete_sound(&services, old.id, &old.path, folder.as_deref(), false) {
                    // Separate files that stay are no failure of the recording.
                    Ok(Outcome::Gone(left)) => {
                        gone += 1;
                        if let Some(problem) = left {
                            log::failed("Moving separate files to the recycle bin", &problem);
                        }
                    }
                    Ok(Outcome::NoTranscript) => without += 1,
                    Ok(Outcome::NoBin(_)) => kept += 1,
                    Err(problem) => {
                        log::failed("Deleting an audio file", &problem);
                        kept += 1;
                    }
                }
            }
            Ok(Done::Sounds {
                gone,
                without,
                kept,
            })
        });
        self.recycling.push(work);
    }

    /// An entry goes only after its file did, so a failure loses nothing.
    fn start_bulk(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        all: Vec<Old>,
        recycle: bool,
    ) {
        self.reading.marked.clear();
        self.selected = None;
        self.trouble = None;
        self.notice.set("Deleting...");
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| {
            let history = History::open(&services.paths.history_file())?;
            let results = crate::ai::results(&services);
            let (mut removed, mut kept) = (0, 0);
            for some in all.chunks(STEP) {
                let mut ids = Vec::new();
                for old in some {
                    // A transcript that is left has no file to move.
                    let kind = old.kind;
                    let stays_on_disk =
                        !recycle || matches!(kind, Kind::Document | Kind::Transcript);
                    if stays_on_disk || is_gone(&old.path) {
                        ids.push(old.id);
                        continue;
                    }
                    match services.desktop.recycle(&old.path) {
                        Ok(()) => ids.push(old.id),
                        Err(e) => {
                            log::failed("Moving a capture to the recycle bin", &e);
                            kept += 1;
                        }
                    }
                }
                removed += history
                    .remove(&ids, CaptureFile::Keep, &results)
                    .map_err(Problem::from)?;
            }
            Ok(Done::Bulk { removed, kept })
        });
        self.recycling.push(work);
    }
}
