//! How the parts of the editor window are arranged.
use super::{Workspace, CAPTURE, LOW, OPEN, TEXT};
use crate::{
    edit::EditPage,
    home::Resident,
    page::{Page, Wish},
    services::Services,
    theme::{
        self, color, controls,
        widgets::{callout, Action, Look},
    },
};
use eframe::egui::{self, CentralPanel, Panel, Ui};
use spyglass_editor::{host_row, is_narrow, HostButton};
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
        let settings = button(
            Icon::OpenSettings,
            "Settings",
            "Keys, folders, text and AI.",
        );
        let about = button(
            Icon::Share,
            "Coffee",
            "Buy me a coffee: about Spyglass and what is new.",
        );
        let help = button(Icon::Help, "Help", "What Spyglass can do, with a search.");
        let mut buttons = vec![history, open, capture, settings, about, help];
        // With room for a side bar it is a tab there.
        if self.current.as_ref().is_some_and(|c| c.is_open()) && self.side.narrow {
            buttons.push(HostButton {
                selected: self.side.text_open,
                ..button(
                    Icon::CaptureText,
                    "Text and tags",
                    "Read the words in this picture, describe it and give it tags.",
                )
            });
        }
        buttons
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
        self.side.narrow = is_narrow(&ctx);
        self.work_line(ui, services, wishes);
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
            let current = match &self.current {
                Some(current) => Some(current.file().to_path_buf()),
                None => self
                    .recording
                    .as_ref()
                    .map(|r| r.entry.path.clone())
                    .or_else(|| self.side.document.as_ref().map(|d| d.path.clone())),
            };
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
            Some(recording) => recording.hear(self.history.message(&ctx)),
            None => {
                if let Some(text) = self.history.message(&ctx) {
                    self.say(text);
                }
            }
        }
        // The question about edits that are not saved is in the editor, and must be seen.
        if self.current.as_ref().is_some_and(EditPage::is_stuck) {
            self.side.text_open = false;
        }
        let covered = self.text_side(ui, services);
        let beside = self.side.text_open;
        let buttons = self.buttons();
        let held = self.history.is_asking() || self.side.is_asking();
        let asked = match &mut self.current {
            // "Text and tags" fills the window. What was being drawn is handed over first.
            Some(current) if covered => {
                current.pause(services);
                current.tick(&ctx, services)
            }
            Some(current) => {
                current.set_lead(buttons);
                current.hold(held);
                current.set_beside(beside);
                current.set_tab((!self.side.narrow).then_some((TEXT, "Text and tags")));
                let asked = current.show(ui, services);
                if current.take_wants_properties() && beside {
                    self.side.text_open = false;
                    ctx.request_repaint();
                }
                asked
            }
            None => {
                CentralPanel::default()
                    .frame(frame(p.base, 12, 8))
                    .show(ui, |ui| match &mut self.recording {
                        Some(recording) => recording.show(ui, services, &mut self.history),
                        None if self.side.document.is_some() => {
                            self.document(ui, services, &ctx);
                        }
                        None => self.empty_canvas(ui, services, wishes),
                    });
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
