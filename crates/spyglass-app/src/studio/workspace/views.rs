//! How the parts of the editor window are arranged.
use super::{Workspace, CAPTURE, LOW, OPEN};
use crate::{
    home::Resident,
    page::{Page, Wish},
    services::Services,
    theme::{
        self, color, controls,
        widgets::{callout, Action, Look},
    },
};
use eframe::egui::{self, CentralPanel, Panel, Ui};
use spyglass_editor::{host_row, HostButton};
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

impl Workspace {
    fn buttons(&self) -> Vec<HostButton> {
        let absent = matches!(self.resident, Resident::Absent | Resident::Failed);
        let button = |icon, label, tip| HostButton {
            icon,
            label,
            tip,
            selected: false,
            enabled: true,
        };
        let history = button(
            Icon::OpenHistory,
            "History",
            "Search and manage all your captures in their own window.",
        );
        let open = button(
            Icon::Folder,
            "Open file",
            "Opens a picture as a capture of its own (Ctrl+O).",
        );
        let capture = HostButton {
            enabled: !absent,
            ..button(
                Icon::CaptureRegion,
                "New capture",
                match absent {
                    true => "Spyglass is not running. Start it to take a capture.",
                    false => "Choose an area of the screen.",
                },
            )
        };
        vec![history, open, capture]
    }

    /// Draws the window. Gives what the capture asks for.
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        wishes: &mut Vec<Wish>,
    ) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        let frame = |fill, x: i8, y: i8| {
            let margin = egui::Margin::symmetric(x, y);
            egui::Frame::new().fill(color(fill)).inner_margin(margin)
        };
        // The editor draws these buttons in its own tool row.
        if !self.current.as_ref().is_some_and(|c| c.is_open()) {
            let buttons = self.buttons();
            Panel::top("window tools")
                .frame(frame(p.window, 8, 4))
                .show(ui, |ui| {
                    if let Some(button) = host_row(ui, &buttons) {
                        self.pressed(&ctx, services, button, wishes);
                    }
                });
        }
        if let Some(trouble) = self.trouble.clone() {
            Panel::top("window trouble")
                .frame(frame(p.window, 8, 4))
                .show(ui, |ui| {
                    callout(ui, Icon::Warning, "That did not work", &trouble, |ui| {
                        let close = Action::new(Icon::Close, "Close this message");
                        if close.show(ui).clicked() {
                            self.trouble = None;
                        }
                    });
                });
        }
        let nothing = self.current.is_none() && self.history.is_without_captures();
        if ui.available_height() >= LOW && !nothing {
            let mut picked = None;
            let current = self.current.as_ref().map(|c| c.file().to_path_buf());
            Panel::bottom("recent captures")
                .frame(frame(p.window, 8, 4))
                .show(ui, |ui| {
                    if !self.strip_hidden {
                        picked = self.history.strip(ui, services, current.as_deref());
                        return;
                    }
                    let show = Action::new(Icon::OpenHistory, "Show recent captures");
                    if show.look(Look::Quiet).show(ui).clicked() {
                        self.strip_hidden = false;
                    }
                });
            if let Some(picked) = picked {
                self.picked(&ctx, services, picked, wishes);
            }
        }
        match &mut self.recording {
            Some(card) => {
                card.hear(self.history.message(&ctx));
                if !card.show(&ctx, services, &mut self.history) {
                    self.recording = None;
                }
            }
            None => {
                if let Some(text) = self.history.message(&ctx) {
                    self.say(text);
                }
            }
        }
        let buttons = self.buttons();
        let held = self.history.is_asking() || self.recording.is_some();
        let asked = match &mut self.current {
            Some(current) => {
                current.set_lead(buttons);
                current.hold(held);
                current.show(ui, services)
            }
            None => {
                CentralPanel::default()
                    .frame(frame(p.base, 12, 8))
                    .show(ui, |ui| self.empty_canvas(ui, services, wishes));
                Vec::new()
            }
        };
        self.history.end();
        asked
    }

    fn empty_canvas(&mut self, ui: &mut Ui, services: &Arc<Services>, wishes: &mut Vec<Wish>) {
        let ctx = ui.ctx().clone();
        let buttons = self.buttons();
        let history = !self.history.is_without_captures();
        ui.add_space((ui.available_height() / 5.0).min(90.0));
        ui.vertical_centered(|ui| {
            controls::heading(ui, "No capture open");
            ui.add_space(10.0);
            let new = Action::new(Icon::CaptureRegion, "Take a new capture").look(Look::Main);
            if ui
                .add_enabled_ui(buttons[CAPTURE].enabled, |ui| new.show(ui))
                .inner
                .clicked()
            {
                self.pressed(&ctx, services, CAPTURE, wishes);
            }
            let open = Action::new(Icon::Folder, "Open a picture").look(Look::Outlined);
            if open.show(ui).clicked() {
                self.pressed(&ctx, services, OPEN, wishes);
            }
            ui.add_space(10.0);
            controls::muted(ui, "You can also drop a picture here.");
            if history {
                controls::muted(ui, "Or choose one below.");
            }
            if !buttons[CAPTURE].enabled {
                controls::muted(ui, buttons[CAPTURE].tip);
            }
        });
    }
}
