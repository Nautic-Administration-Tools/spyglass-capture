//! What the editor window shows beside the picture and tools: "Text and tags", a document from
//! outside, and the quiet line about background work.
use super::Workspace;
use crate::{
    ai::{self, jobs, text::TextPanel, Watch},
    history::{self, HistoryPage, RecordingAction},
    page::Wish,
    services::Services,
    theme::{
        self, color, controls,
        widgets::{Action, Look},
    },
};
use eframe::egui::{self, CentralPanel, Context, Panel, ScrollArea, Ui};
use spyglass_core::history::Entry;
use spyglass_ui_model::{icons::Icon, studio::View};
use std::{sync::Arc, time::Duration};

/// Below this the picture and the panel do not fit beside each other.
const NARROW: f32 = 640.0;

#[derive(Default)]
pub struct Side {
    pub(super) text_open: bool,
    /// The window has no room for a side bar beside the picture and the tools.
    pub(super) narrow: bool,
    panel: Option<TextPanel>,
    /// A PDF or another file that Spyglass cannot show, chosen in the strip.
    pub(super) document: Option<Entry>,
    /// What the background work does now, for the line at the bottom.
    line: Option<Watch<Option<String>>>,
}

impl Side {
    /// A question of "Text and tags" is in front.
    pub(super) fn is_asking(&self) -> bool {
        self.panel.as_ref().is_some_and(TextPanel::is_asking)
    }

    /// Saves what is not saved yet.
    pub(super) fn flush(&mut self) {
        if let Some(panel) = &mut self.panel {
            panel.flush();
        }
    }

    pub(super) fn unseen(&mut self) {
        self.line = None;
    }
}

/// "Transcribing, about 6 minutes left  ·  2 waiting". `None` when nothing is to be done.
fn line_of(snapshot: &jobs::Snapshot) -> Option<String> {
    let waiting = snapshot.waiting.len();
    let mut parts = match (snapshot.running.first(), waiting) {
        (Some((job, progress)), _) => vec![jobs::progress_text(job, progress.as_ref()).0],
        (None, 0) => return None,
        (None, _) => vec![snapshot.why_waiting()],
    };
    if waiting > 0 {
        parts.push(format!("{waiting} waiting"));
    }
    Some(parts.join("  ·  "))
}

impl Workspace {
    /// Call it first, so that the line is the lowest thing in the window.
    pub(super) fn work_line(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        wishes: &mut Vec<Wish>,
    ) {
        let ctx = ui.ctx().clone();
        let watch = self.side.line.get_or_insert_with(|| {
            let queue = ai::queue(services);
            Watch::start(&ctx, Duration::from_secs(1), move || {
                line_of(&jobs::read(&queue))
            })
        });
        let Some(Some(text)) = watch.latest().cloned() else {
            return;
        };
        let p = theme::current(&ctx);
        let frame = egui::Frame::new()
            .fill(color(p.window))
            .inner_margin(egui::Margin::symmetric(8, 2));
        Panel::bottom("background work")
            .frame(frame)
            .show(ui, |ui| {
                let line = Action::new(Icon::Working, &text)
                    .name("Open background work")
                    .look(Look::Quiet);
                let line = line.show(ui);
                controls::announce(&line);
                if line.on_hover_text(&text).clicked() {
                    wishes.push(Wish::Open(View::Work));
                }
            });
    }

    /// The panel beside the picture, in the place of the properties. Call it before the canvas is
    /// drawn. True when it takes the place of the picture too.
    pub(super) fn text_side(&mut self, ui: &mut Ui, services: &Arc<Services>) -> bool {
        let file = self
            .current
            .as_ref()
            .filter(|c| c.is_open())
            .map(|c| c.file());
        let Some(file) = file.filter(|_| self.side.text_open) else {
            // Closing it saves what was typed.
            if self.side.document.is_none() {
                self.side.panel = None;
            }
            return false;
        };
        if self.side.panel.as_ref().is_none_or(|p| p.file != file) {
            self.side.panel = Some(TextPanel::new(file.to_path_buf()));
        }
        let p = theme::current(ui.ctx());
        let width = ui.available_width();
        let frame = egui::Frame::new()
            .fill(color(p.window))
            .inner_margin(egui::Margin::symmetric(10, 8));
        let mut close = false;
        let narrow = width < NARROW;
        let content = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                // The same two tabs as above the properties.
                ui.spacing_mut().item_spacing.x = 4.0;
                close |= controls::chip(ui, "Properties", "Properties", false).clicked();
                controls::chip(ui, "Text and tags", "Text and tags", true);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hide = Action::new(Icon::Close, "").name("Hide text and tags");
                    close |= hide.look(Look::Quiet).show(ui).clicked();
                });
            });
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                if let Some(panel) = &mut self.side.panel {
                    panel.show(ui, services);
                }
            });
        };
        if narrow {
            CentralPanel::default().frame(frame).show(ui, content);
        } else {
            Panel::right("text and tags")
                .frame(frame)
                .resizable(true)
                .default_size((width * 0.32).clamp(240.0, 320.0))
                .size_range(220.0..=(width * 0.5).max(240.0))
                .show(ui, content);
        }
        if close {
            self.side.text_open = false;
            ui.ctx().request_repaint();
        }
        narrow
    }

    pub(super) fn show_document(&mut self, entry: Entry) {
        self.side.panel = Some(TextPanel::of(&entry));
        self.side.document = Some(entry);
    }

    pub(super) fn drop_document(&mut self) {
        if self.side.document.take().is_some() {
            self.side.panel = None;
        }
    }

    /// A document in place of the canvas.
    pub(super) fn document(&mut self, ui: &mut Ui, services: &Arc<Services>, ctx: &Context) {
        let Some(entry) = self.side.document.clone() else {
            return;
        };
        let mut action = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = ui.available_width().min(640.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width - 10.0);
                    controls::title(ui, &history::name(&entry));
                    controls::muted(ui, &history::facts(&entry, services));
                    ui.horizontal_wrapped(|ui| {
                        let open = Action::new(Icon::Play, "Open").look(Look::Main);
                        if open.show(ui).clicked() {
                            action = Some(RecordingAction::Play);
                        }
                        if Action::new(Icon::Folder, "Show in folder")
                            .show(ui)
                            .clicked()
                        {
                            action = Some(RecordingAction::ShowInFolder);
                        }
                    });
                    ui.add_space(8.0);
                    if let Some(panel) = &mut self.side.panel {
                        panel.show(ui, services);
                    }
                });
            });
        });
        if let Some(action) = action {
            HistoryPage::recording_action(&mut self.history, ctx, services, &entry, action);
        }
    }
}
