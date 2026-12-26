//! What the history knows from reading and transcribing: tags and categories to filter on, the
//! panel beside the list, undoing a name, and the same request for several captures at once.
use super::{librarian::Order, Done, HistoryPage};
use crate::{
    ai::{self, download::Outcome, download::Requester, text::TextPanel},
    services::Services,
    theme::{
        self, color, controls,
        controls::{dropdown, one_line},
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::{self, CentralPanel, Context, Panel, ScrollArea, Ui};
use spyglass_core::{
    ai::{Want, Work as AiWork},
    history::{Entry, Kind},
    registry::Problem,
};
use spyglass_ui_model::icons::Icon;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// What can be filtered on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facets {
    pub tags: Vec<String>,
    pub categories: Vec<String>,
    pub to_check: u64,
}

/// Below this the list and the panel do not fit beside each other.
const NARROW: f32 = 620.0;

#[derive(Default)]
pub struct Reading {
    pub facets: Facets,
    pub tag: Option<String>,
    pub category: Option<String>,
    pub to_check: bool,
    /// Several captures that are chosen together, by their id.
    pub marked: BTreeMap<i64, Entry>,
    /// Where a choice with Shift starts: its place and the capture itself.
    pub anchor: Option<(usize, i64)>,
    /// `None`: open for a document, closed for anything else.
    text_open: Option<bool>,
    narrow: bool,
    panel: Option<(i64, TextPanel)>,
    /// Whether the chosen capture got a new name, by its id and the round it was asked in.
    renamed: Option<((i64, u64), bool)>,
    asking: Work<((i64, u64), bool)>,
    requester: Requester,
}

/// Renames back to the earlier name, never over another file.
fn move_back(from: &Path, to: &Path) -> std::io::Result<()> {
    // Claims the name first. That fails when somebody else has it.
    fs::File::create_new(to)?;
    fs::rename(from, to).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

fn sources_of(file: &Path) -> PathBuf {
    super::details::sources_folder(file)
}

/// Gives a file the name back that it had before Spyglass found a better one. Gives its place.
pub fn undo_name(services: &Services, id: &str) -> Result<PathBuf, Problem> {
    let results = ai::results(services);
    let gone = || Problem::new("The earlier name is not known any more.", "no result");
    let result = results.get(id).ok_or_else(gone)?;
    let earlier = result.earlier_name.clone().ok_or_else(gone)?;
    let now = result.original.clone();
    let failed = |e: std::io::Error| {
        let text = match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                "Another file has the earlier name now, so this one keeps its name."
            }
            _ => "The name could not be changed back. Close programs that use the file.",
        };
        Problem::new(text, e.to_string())
    };
    move_back(&now, &earlier).map_err(failed)?;
    let (sources, before) = (sources_of(&now), sources_of(&earlier));
    if sources.is_dir() && !before.exists() {
        let _ = fs::rename(sources, before);
    }
    results
        .change(id, |r| {
            r.original.clone_from(&earlier);
            r.earlier_name = None;
        })
        .map_err(|e| {
            let text = "The name is back, but the history did not hear of it.";
            Problem::new(text, e.to_string())
        })?;
    Ok(earlier)
}

/// What can be asked for this capture.
fn can_read(entry: &Entry) -> bool {
    matches!(entry.kind, Kind::Image | Kind::Document)
}

fn can_transcribe(entry: &Entry) -> bool {
    matches!(entry.kind, Kind::Audio | Kind::Video)
}

impl HistoryPage {
    pub(super) fn facet_filters(&mut self, ui: &mut Ui) -> bool {
        let reading = &mut self.reading;
        let mut changed = false;
        let pick = |all: &str, list: &[String]| {
            let mut options = vec![(None, all.to_owned())];
            options.extend(list.iter().map(|t| (Some(t.clone()), t.clone())));
            options
        };
        if !reading.facets.tags.is_empty() || reading.tag.is_some() {
            let options = pick("All tags", &reading.facets.tags);
            changed |= dropdown(ui, "Tag", 110.0, &mut reading.tag, &options);
        }
        if !reading.facets.categories.is_empty() || reading.category.is_some() {
            let options = pick("All categories", &reading.facets.categories);
            changed |= dropdown(ui, "Category", 130.0, &mut reading.category, &options);
        }
        if reading.facets.to_check > 0 || reading.to_check {
            let label = format!("To check ({})", reading.facets.to_check);
            let chip = controls::chip(ui, &label, &label, reading.to_check);
            if chip.on_hover_text("Results that are not certain").clicked() {
                reading.to_check = !reading.to_check;
                changed = true;
            }
        }
        changed
    }

    /// Chooses or lets go of one capture, with Ctrl. The one chosen before comes along.
    pub(super) fn toggle(&mut self, before: Option<Entry>, entry: &Entry) {
        let marked = &mut self.reading.marked;
        if marked.is_empty() {
            if let Some(before) = before.filter(|b| b.id != entry.id) {
                marked.insert(before.id, before);
            }
        }
        if marked.remove(&entry.id).is_none() {
            marked.insert(entry.id, entry.clone());
        }
    }

    /// All from where the choice started up to this place, with Shift. Going back lets go again.
    pub(super) fn mark_range(&mut self, to: usize) {
        let anchor = &mut self.reading.anchor;
        *anchor = anchor.or(self.selected);
        let from = anchor.map_or(to, |a| a.0);
        let mut marked = BTreeMap::new();
        for index in from.min(to)..=from.max(to) {
            match self.entry(index) {
                Some(entry) => drop(marked.insert(entry.id, entry.clone())),
                // Far away, and not in memory now. What was chosen there stays chosen.
                None => marked.extend(std::mem::take(&mut self.reading.marked)),
            }
        }
        self.reading.marked = marked;
    }

    /// Lets go of several captures, and gives the keyboard back to the list.
    pub(super) fn choose_none(&mut self) {
        self.reading.marked.clear();
        self.grid.focus_again();
    }

    /// Whether the chosen capture has an earlier name to go back to.
    pub(super) fn is_renamed(&self, id: i64) -> bool {
        let known = self.reading.renamed;
        known.is_some_and(|((of, _), renamed)| of == id && renamed)
    }

    pub(super) fn hear_reading(&mut self, ctx: &Context, services: &Arc<Services>) {
        if let Some(Ok(answer)) = self.reading.asking.take() {
            self.reading.renamed = Some(answer);
        }
        match self.reading.requester.show(ctx, services) {
            Some(Outcome::Queued(ids)) => {
                let n = ids.len();
                let files = if n == 1 { "file" } else { "files" };
                self.notice
                    .set(format!("{n} {files} added to Background work."));
            }
            Some(Outcome::Failed(text)) => self.trouble = Some(text),
            Some(Outcome::Cancelled) | None => {}
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let asked = (entry.id, self.round);
        let id = entry.read.as_ref().map(|r| r.id.clone());
        let known = self.reading.renamed.map(|(of, _)| of);
        if known == Some(asked) || self.reading.asking.is_running() {
            return;
        }
        let Some(id) = id else {
            self.reading.renamed = Some((asked, false));
            return;
        };
        let results = ai::results(services);
        self.reading.asking.start(ctx, move |_| {
            let renamed = results.get(&id).and_then(|r| r.earlier_name).is_some();
            Ok((asked, renamed))
        });
    }

    pub(super) fn undo_name(&mut self, ctx: &Context, services: &Arc<Services>, entry: &Entry) {
        let Some(read) = &entry.read else { return };
        if let Some((_, panel)) = &mut self.reading.panel {
            panel.flush();
        }
        self.reading.panel = None;
        let (services, id) = (services.clone(), read.id.clone());
        self.work.start(ctx, move |_| {
            undo_name(&services, &id)?;
            Ok(Done::Renamed)
        });
    }

    pub fn after_renaming(&mut self) {
        self.notice.set("The earlier name is back.");
        self.reading.renamed = None;
        // The librarian takes the new place into the history and says so.
        self.ask(Order::Results);
    }

    fn ask_for(&mut self, ctx: &Context, services: &Arc<Services>, want: Want) {
        let works = self
            .reading
            .marked
            .values()
            .filter(|e| match want {
                Want::Transcript => can_transcribe(e),
                _ => can_read(e),
            })
            .map(|e| AiWork {
                file: e.path.clone(),
                want: vec![want],
                application: e.app.clone(),
                time_ms: e.time_ms,
                rename: want == Want::Transcript && services.settings.get().ai.name_recordings,
                ..Default::default()
            })
            .collect();
        self.reading.requester.ask(ctx, services, works);
    }

    /// The bar at the bottom while several captures are chosen.
    pub(super) fn several(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        let count = self.reading.marked.len();
        one_line(ui, &format!("{count} captures chosen"), true);
        let text = self.notice.text(&ctx);
        match text {
            Some(text) => controls::announce(&one_line(ui, &text, false)),
            None => drop(one_line(ui, "Hold Ctrl or Shift to choose more.", false)),
        }
        let read = self.reading.marked.values().any(can_read);
        let said = self.reading.marked.values().any(can_transcribe);
        let mut want = None;
        ui.horizontal_wrapped(|ui| {
            if read {
                let get = Action::new(Icon::CaptureText, "Get the text").look(Look::Main);
                if get.show(ui).clicked() {
                    want = Some(Want::Text);
                }
                if Action::new(Icon::Edit, "Describe and tag")
                    .show(ui)
                    .clicked()
                {
                    want = Some(Want::Describe);
                }
            }
            if said
                && Action::new(Icon::RecordAudio, "Transcribe")
                    .show(ui)
                    .clicked()
            {
                want = Some(Want::Transcript);
            }
            if Action::new(Icon::Delete, "Delete").show(ui).clicked() {
                self.delete_chosen();
            }
            if Action::new(Icon::Close, "Choose none").show(ui).clicked() {
                self.choose_none();
            }
        });
        if let Some(want) = want {
            self.ask_for(&ctx, services, want);
        }
    }

    /// Whether the panel beside the list is shown for this capture.
    fn shows_text(&self, entry: &Entry) -> bool {
        // By itself only where there is room for the list too.
        let usual = entry.kind == Kind::Document && !self.reading.narrow;
        can_read(entry) && self.reading.text_open.unwrap_or(usual)
    }

    pub(super) fn toggle_text(&mut self) {
        let shown = self.selected_entry().is_some_and(|e| self.shows_text(e));
        self.reading.text_open = Some(!shown);
    }

    /// True when it fills the window.
    pub(super) fn text_side(&mut self, ui: &mut Ui, services: &Arc<Services>) -> bool {
        self.reading.narrow = ui.available_width() < NARROW;
        let entry = self
            .selected_entry()
            .filter(|e| self.shows_text(e))
            .cloned();
        let room = ui.available_width();
        let Some(entry) = entry.filter(|_| self.reading.marked.len() < 2) else {
            // Dropping it saves what was typed.
            if self.selected_entry().is_some() {
                self.reading.panel = None;
            }
            return false;
        };
        let other = self.reading.panel.as_ref();
        if other.is_none_or(|(id, p)| *id != entry.id || p.file != entry.path) {
            self.reading.panel = Some((entry.id, TextPanel::of(&entry)));
        }
        let p = theme::current(ui.ctx());
        let frame = egui::Frame::new()
            .fill(color(p.window))
            .inner_margin(egui::Margin::symmetric(10, 8));
        let mut close = false;
        let narrow = self.reading.narrow;
        let content = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                controls::title(ui, "Text and tags");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hide = Action::new(Icon::Close, "Hide").name("Hide text and tags");
                    close = hide.look(Look::Quiet).show(ui).clicked();
                });
            });
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                if let Some((_, panel)) = &mut self.reading.panel {
                    panel.show(ui, services);
                }
            });
        };
        if narrow {
            CentralPanel::default().frame(frame).show(ui, content);
        } else {
            Panel::right("history text")
                .frame(frame)
                .resizable(true)
                .default_size((room * 0.34).clamp(220.0, 340.0))
                .size_range(200.0..=(room * 0.6).max(220.0))
                .show(ui, content);
        }
        if close {
            self.reading.text_open = Some(false);
            self.grid.focus_again();
            ui.ctx().request_repaint();
        }
        narrow
    }

    /// Saves what was typed in the panel, before the window closes.
    pub(super) fn flush_text(&mut self) {
        if let Some((_, panel)) = &mut self.reading.panel {
            panel.flush();
        }
    }
}

impl Facets {
    pub fn read(history: &spyglass_core::history::History) -> Self {
        let names = |list: Result<Vec<(String, u64)>, _>| {
            let list: Vec<(String, u64)> = list.unwrap_or_default();
            list.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        let query = spyglass_core::history::Query {
            to_check: true,
            ..Default::default()
        };
        Self {
            tags: names(history.tags().map_err(drop)),
            categories: names(history.categories().map_err(drop)),
            to_check: history.page(&query, 0, 1).map_or(0, |p| p.total),
        }
    }
}

#[cfg(test)]
mod tests;
