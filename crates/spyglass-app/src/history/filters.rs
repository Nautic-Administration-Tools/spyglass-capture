//! Above the list of the history window: the search and the filters, and what is shown in place of
//! the list.
use super::{dates::When, groups::GroupBy, librarian::Order, HistoryPage};
use crate::theme::{
    controls::{self, choices, dropdown},
    widgets::{callout, Action, Look},
};
use eframe::egui::Ui;
use spyglass_core::history::{HistoryError, Kind};
use spyglass_ui_model::icons::Icon;

impl HistoryPage {
    pub(super) fn filters(&mut self, ui: &mut Ui) {
        let mut changed = false;
        // As high as the buttons, so that everything in the row lines up.
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal_wrapped(|ui| {
            let room = ui.available_width();
            let width = if room > 890.0 {
                room - 620.0
            } else {
                room - 16.0
            };
            let hint = "Search names, programs, tags and text";
            let field = controls::field(ui, "Search the history", &mut self.text, hint, width);
            changed |= field.changed() | controls::escape_clears(&field, &mut self.text);
            let kinds = [
                (None, "All kinds".to_owned()),
                (Some(Kind::Image), "Pictures".to_owned()),
                (Some(Kind::Video), "Videos".to_owned()),
                (Some(Kind::Audio), "Audio".to_owned()),
                (Some(Kind::Transcript), "Transcripts".to_owned()),
                (Some(Kind::Animation), "Animations".to_owned()),
                (Some(Kind::Document), "Documents".to_owned()),
            ];
            changed |= dropdown(ui, "Kind", 110.0, &mut self.kind, &kinds);
            let mut group = self.group;
            let dates = When::ALL.map(|(when, label)| (when, label.to_owned()));
            changed |= dropdown(ui, "Date", 130.0, &mut self.when, &dates);
            let mut pinned = self.pinned_only;
            let options = [(false, "All"), (true, "Favourites")];
            changed |= choices(ui, "Show", &mut pinned, &options);
            self.pinned_only = pinned;
            let groups = GroupBy::ALL.map(|(by, label)| (by, label.to_owned()));
            changed |= dropdown(ui, "Group by", 110.0, &mut group, &groups);
            self.group = group;
            changed |= self.facet_filters(ui);
            let old = Action::new(Icon::Delete, "Clean up...").look(Look::Quiet);
            if old.show(ui).clicked() {
                self.clean_up();
            }
        });
        if changed {
            self.search();
        }
    }

    fn is_filtered(&self) -> bool {
        !self.text.trim().is_empty()
            || self.kind.is_some()
            || self.when != When::Any
            || self.pinned_only
            || self.reading.tag.is_some()
            || self.reading.category.is_some()
            || self.reading.to_check
    }

    pub(super) fn messages(&mut self, ui: &mut Ui) {
        if let Some(problem) = self.unusable.clone() {
            let title = "The history cannot be opened";
            let can_restart = matches!(problem, HistoryError::Damaged { .. });
            callout(ui, Icon::Warning, title, &problem.to_string(), |ui| {
                if can_restart {
                    let fresh = Action::new(Icon::Check, "Keep the old file and start fresh");
                    if fresh.look(Look::Main).show(ui).clicked() {
                        self.ask(Order::StartFresh);
                    }
                }
                let again = Action::new(Icon::TryAgain, "Try again").show(ui);
                if again.clicked() {
                    self.unusable = None;
                    self.reload();
                }
            });
        }
        if let Some(backup) = self.backup.clone() {
            let body = format!("The old one is kept as {}.", backup.display());
            callout(ui, Icon::Check, "You have a new history", &body, |ui| {
                if Action::new(Icon::Close, "Close this message")
                    .show(ui)
                    .clicked()
                {
                    self.backup = None;
                }
            });
        }
        if let Some(trouble) = self.trouble.clone() {
            callout(ui, Icon::Warning, "That did not work", &trouble, |ui| {
                if Action::new(Icon::Close, "Close this message")
                    .show(ui)
                    .clicked()
                {
                    self.trouble = None;
                }
            });
        }
    }

    pub(super) fn empty(&mut self, ui: &mut Ui) {
        ui.add_space(36.0);
        ui.vertical_centered(|ui| {
            if self.is_filtered() {
                controls::heading(ui, "Nothing found");
                controls::muted(ui, "Try another word, or show all captures.");
                ui.add_space(6.0);
                let all = Action::new(Icon::OpenHistory, "Show all captures");
                if all.show(ui).clicked() {
                    self.text.clear();
                    (self.kind, self.when, self.pinned_only) = (None, When::Any, false);
                    let reading = &mut self.reading;
                    (reading.tag, reading.category, reading.to_check) = (None, None, false);
                    self.search();
                }
            } else {
                controls::heading(ui, "No captures yet");
                let text = "Your captures appear here as soon as you take them.";
                controls::muted(ui, text);
            }
        });
    }
}
