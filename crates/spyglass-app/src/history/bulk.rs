//! Deleting many captures at once: the chosen ones, or all that are older than some months.
use super::{librarian::Order, Done, HistoryPage};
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

pub(super) enum Bulk {
    Chosen(Vec<Old>),
    Older {
        months: u32,
        /// The time that was asked about last.
        asked: Option<i64>,
        found: Option<Vec<Old>>,
    },
}

#[derive(Clone, Copy)]
enum Choice {
    Recycle,
    OnlyEntries,
    Cancel,
}

impl HistoryPage {
    pub(super) fn delete_chosen(&mut self) {
        let chosen = self.reading.marked.values().map(|e| Old {
            id: e.id,
            path: e.path.clone(),
            kind: e.kind,
        });
        self.bulk = Some(Bulk::Chosen(chosen.collect()));
    }

    pub(super) fn delete_older(&mut self) {
        self.bulk = Some(Bulk::Older {
            months: MONTHS,
            asked: None,
            found: None,
        });
    }

    pub(super) fn hear_older(&mut self, time_ms: i64, old: Vec<Old>) {
        if let Some(Bulk::Older { asked, found, .. }) = &mut self.bulk {
            if *asked == Some(time_ms) {
                *found = Some(old);
            }
        }
    }

    pub(super) fn ask_bulk(&mut self, ctx: &Context, services: &Arc<Services>) {
        let now = (services.now_ms)();
        let Some(mut bulk) = self.bulk.take() else {
            return;
        };
        if let Bulk::Older {
            months,
            asked,
            found,
        } = &mut bulk
        {
            // Rounded, so that the same question is not asked in every pass.
            let time = now - now.rem_euclid(3_600_000) - i64::from(*months) * MONTH_MS;
            if *asked != Some(time) {
                (*asked, *found) = (Some(time), None);
                self.ask(Order::Older(time));
            }
        }
        let title = match &bulk {
            Bulk::Chosen(all) => format!("Delete {} captures?", all.len()),
            Bulk::Older { .. } => "Delete old captures?".to_owned(),
        };
        let (choice, closed) = controls::dialog(ctx, "delete many", &title, |ui| {
            let count = match &mut bulk {
                Bulk::Chosen(all) => Some(all.len()),
                Bulk::Older { months, found, .. } => {
                    ui.horizontal(|ui| {
                        controls::text(ui, "Older than");
                        let field = egui::DragValue::new(months)
                            .range(1..=600)
                            .suffix(" months");
                        ui.add(field);
                    });
                    let count = found.as_ref().map(Vec::len);
                    match count {
                        None => controls::muted(ui, "Counting..."),
                        Some(1) => controls::text(ui, "1 capture. Favourites stay."),
                        Some(n) => controls::text(ui, &format!("{n} captures. Favourites stay.")),
                    };
                    count
                }
            };
            ui.add_space(4.0);
            let text = "Text and tags that were read from them are deleted too. Documents and \
                        separate files of recordings always stay where they are.";
            controls::muted(ui, text);
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                // Cancel has the keyboard: Enter does nothing final.
                if count.is_some_and(|n| n > 0) {
                    let bin = Action::new(Icon::Delete, "Move the files to the recycle bin");
                    if bin.look(Look::Main).show(ui).clicked() {
                        choice = Some(Choice::Recycle);
                    }
                    let only = Action::new(Icon::Check, "Remove from history only");
                    if only.show(ui).clicked() {
                        choice = Some(Choice::OnlyEntries);
                    }
                }
                let cancel = Action::new(Icon::Close, "Cancel").show(ui);
                controls::start_here(&cancel);
                if cancel.clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
            choice
        });
        let recycle = match choice {
            Some(Choice::Recycle) => Some(true),
            Some(Choice::OnlyEntries) => Some(false),
            None if !closed => {
                self.bulk = Some(bulk);
                return;
            }
            Some(Choice::Cancel) | None => None,
        };
        if let Some(recycle) = recycle {
            let all = match bulk {
                Bulk::Chosen(all) => all,
                Bulk::Older { found, .. } => found.unwrap_or_default(),
            };
            self.start_bulk(ctx, services, all, recycle);
        }
        controls::keep_focus_here(ctx);
        self.grid.focus_again();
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
                    let stays_on_disk = !recycle || old.kind == Kind::Document;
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
