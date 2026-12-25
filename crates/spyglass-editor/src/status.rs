//! The bar at the bottom: whether the edits are saved, and the zoom.
use crate::{
    bars::{note, GAP},
    editor::{Editor, SaveState},
    icons::{self, Icon},
    widgets::{colors, divider, text_width, tint, Button, ROW},
};
use egui::{vec2, Align2, FontId, RichText, Sense, Stroke, Ui, Vec2};
use spyglass_core::document::Shape;
use spyglass_ui_model::icons::Icon as Shared;

/// Room for the longest normal message.
const MESSAGE: f32 = 350.0;
const KEPT: &str = "Edits saved. The original file still shows what you hid.";

impl Editor {
    pub(crate) fn status_bar(&mut self, ui: &mut Ui, wide: bool) {
        // The message about saving must be readable, so it gets a row in a smaller window.
        let both = self.zoom_width(ui) + self.main_width(ui) + 7.0;
        let two_rows = !wide && both + MESSAGE > ui.available_width();
        ui.spacing_mut().item_spacing.y = GAP;
        ui.horizontal(|ui| {
            ui.set_height(ROW);
            ui.spacing_mut().item_spacing.x = GAP;
            let zoom = self.zoom_width(ui);
            let right = if wide || two_rows { zoom } else { both };
            self.saved(ui, right);
            if wide {
                let p = colors(ui);
                let name = self.path.file_name().unwrap_or_default().to_string_lossy();
                let (w, h) = (self.original().width(), self.original().height());
                let text = format!("{name}   {w} × {h}");
                note(ui, RichText::new(text).color(tint(p.muted)), right);
            }
            ui.add_space((ui.available_width() - right).max(0.0));
            self.zoom_controls(ui);
            if !wide && !two_rows {
                divider(ui);
                self.show_main(ui);
            }
        });
        if two_rows {
            ui.horizontal(|ui| self.show_main(ui));
        }
    }

    fn saved(&mut self, ui: &mut Ui, right: f32) {
        let p = colors(ui);
        let check = Icon::Shared(Shared::Check);
        let warning = Icon::Shared(Shared::Warning);
        let notice = self.notice(ui.ctx());
        let spoken = notice.is_some() || matches!(self.save, SaveState::Failed(_));
        let (icon, text, color) = match (notice, &self.save) {
            (_, SaveState::Failed(why)) => (Some(warning), why.clone(), p.warn),
            (Some(text), _) => (Some(check), text, p.text),
            (None, SaveState::Unchanged) => return,
            (None, SaveState::Saving) => (None, "Saving edits".into(), p.muted),
            // People may send the file itself, because the picture here looks safe.
            (None, SaveState::Saved) if self.hides() => (Some(check), KEPT.into(), p.text),
            (None, SaveState::Saved) => (Some(check), "Edits saved".into(), p.muted),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(20.0, ROW), Sense::hover());
        if let Some(icon) = icon {
            let rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0));
            icons::paint(ui.painter(), rect, icon, p);
        }
        if let Some(said) = note(ui, RichText::new(text).color(tint(color)), right) {
            // Saving happens all the time. Only what somebody waits for is spoken.
            if spoken {
                said.ctx.accesskit_node_builder(said.id, |node| {
                    node.set_live(egui::accesskit::Live::Polite);
                });
            }
        }
        ui.add_space(12.0);
    }

    fn hides(&self) -> bool {
        let mut shapes = self.document().annotations.iter().map(|a| &a.shape);
        shapes.any(|shape| matches!(shape, Shape::Redact { .. }))
    }

    fn zoom_width(&self, ui: &Ui) -> f32 {
        let names = ["Fit", "100%"];
        let words: f32 = names.iter().map(|n| text_width(ui, n, 13.0) + 16.0).sum();
        words + 2.0 * ROW + 46.0 + 5.0 * GAP
    }

    fn zoom_controls(&mut self, ui: &mut Ui) {
        let scale = self.view.scale();
        let small = |ui: &mut Ui, plus: bool, name: &str, key: &str| {
            let response = Button::text("").name(name).key(key).show(ui);
            let line = Stroke::new(1.8, tint(colors(ui).text));
            let at = response.rect.center();
            let painter = ui.painter();
            painter.line_segment([at - vec2(5.0, 0.0), at + vec2(5.0, 0.0)], line);
            if plus {
                painter.line_segment([at - vec2(0.0, 5.0), at + vec2(0.0, 5.0)], line);
            }
            response.clicked()
        };
        if small(ui, false, "Zoom out", "Ctrl+-") {
            self.view.step(false);
        }
        let (rect, response) = ui.allocate_exact_size(vec2(46.0, ROW), Sense::hover());
        let text = format!("{:.0}%", scale * 100.0);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Zoom {text}"))
        });
        let font = FontId::proportional(13.0);
        let color = tint(colors(ui).muted);
        ui.painter()
            .text(rect.center(), Align2::CENTER_CENTER, &text, font, color);
        if small(ui, true, "Zoom in", "Ctrl++") {
            self.view.step(true);
        }
        let fit = Button::text("Fit")
            .name("Fit in the window")
            .key("Ctrl+0")
            .selected(self.view.is_fit());
        if fit.show(ui).clicked() {
            self.view.zoom_to_fit();
        }
        let full = Button::text("100%")
            .name("Actual size")
            .key("Ctrl+1")
            .selected(!self.view.is_fit() && scale == 1.0);
        if full.show(ui).clicked() {
            self.view.zoom_to(1.0, None);
        }
    }
}
