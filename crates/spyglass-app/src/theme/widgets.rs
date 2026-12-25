//! Painted controls with text, icon, focus ring and accessible name.
use super::{color as tint, controls::announce, current, edge, icons, pressed, semibold, RADIUS};
use eframe::egui::{
    self, accesskit, pos2, vec2, Align2, Color32, FontId, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_ui_model::{
    icons::Icon,
    palette::{mix, Palette},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// No border until hovered.
    Quiet,
    Outlined,
    /// The one main action of a view.
    Main,
}

/// Icon before the label, and an optional key at the end.
pub struct Action<'a> {
    pub icon: Icon,
    pub label: &'a str,
    /// Spoken name, when it must say more than the label.
    pub name: &'a str,
    pub key: Option<&'a str>,
    pub look: Look,
    pub selected: Option<bool>,
}

impl<'a> Action<'a> {
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            name: label,
            key: None,
            look: Look::Outlined,
            selected: None,
        }
    }
    pub fn name(self, name: &'a str) -> Self {
        Self { name, ..self }
    }
    pub fn key(self, key: Option<&'a str>) -> Self {
        Self { key, ..self }
    }
    pub fn look(self, look: Look) -> Self {
        Self { look, ..self }
    }
    pub fn selected(self, selected: bool) -> Self {
        Self {
            selected: Some(selected),
            ..self
        }
    }

    /// The width of `show`.
    pub fn width(&self, ui: &Ui) -> f32 {
        let gap = if self.key.is_some() { 7.0 } else { 0.0 };
        let text = text_width(ui, self.label, 13.0);
        8.0 + 16.0 + 6.0 + text + gap + self.key_width(ui) + 9.0
    }

    fn key_width(&self, ui: &Ui) -> f32 {
        self.key.map_or(0.0, |key| text_width(ui, key, 11.5) + 8.0)
    }

    /// One line: icon, label, key.
    pub fn show(self, ui: &mut Ui) -> Response {
        let font = FontId::proportional(13.0);
        let small = FontId::proportional(11.5);
        let key_width = self.key_width(ui);
        let size = vec2(self.width(ui), 28.0);
        let (rect, response, p, color) = self.begin(ui, size);
        self.icon_at(
            ui,
            Rect::from_min_size(rect.min + vec2(8.0, 6.0), Vec2::splat(16.0)),
            p,
        );
        let painter = ui.painter();
        painter.text(
            rect.min + vec2(30.0, 14.0),
            Align2::LEFT_CENTER,
            self.label,
            font,
            color,
        );
        if let Some(key) = self.key {
            let cap = Rect::from_min_size(
                pos2(rect.right() - 7.0 - key_width, rect.top() + 6.0),
                vec2(key_width, 16.0),
            );
            let (line, ink) = match self.look {
                Look::Main => (tint(mix(p.accent, p.on_accent, 0.6)), tint(p.on_accent)),
                _ => (tint(p.border), tint(p.muted)),
            };
            painter.rect_stroke(cap, 3.0, Stroke::new(1.0, line), StrokeKind::Inside);
            painter.text(cap.center(), Align2::CENTER_CENTER, key, small, ink);
        }
        response
    }

    /// A large button over the whole width, with icon and label in the middle.
    pub fn show_wide(self, ui: &mut Ui, height: f32) -> Response {
        let size = vec2(ui.available_width(), height);
        let (rect, response, p, color) = self.begin(ui, size);
        let enabled = ui.is_enabled();
        let color = if enabled { color } else { tint(p.muted) };
        if !enabled {
            let line = Stroke::new(1.0, tint(edge(p)));
            ui.painter()
                .rect(rect, RADIUS, tint(p.surface), line, StrokeKind::Inside);
        }
        let font = semibold(14.0);
        let label = ui.painter().layout_no_wrap(self.label.into(), font, color);
        let left = rect.center().x - (label.size().x + 26.0) / 2.0;
        let icon = Rect::from_center_size(pos2(left + 9.0, rect.center().y), Vec2::splat(18.0));
        match enabled {
            true => self.icon_at(ui, icon, p),
            false => icons::paint_in(ui.painter(), icon, self.icon, color),
        }
        let at = pos2(left + 26.0, rect.center().y - label.size().y / 2.0);
        ui.painter().galley(at, label, color);
        response
    }

    /// A wide row: large icon, label, sentence, key at the right.
    pub fn show_card(self, ui: &mut Ui, size: Vec2, detail: &str) -> Response {
        let (rect, response, p, color) = self.begin(ui, size);
        let icon = Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(24.0));
        self.icon_at(ui, icon, p);
        let painter = ui.painter_at(rect.shrink2(vec2(8.0, 0.0)));
        let left = rect.left_center() + vec2(50.0, 0.0);
        painter.text(
            left - vec2(0.0, 1.0),
            Align2::LEFT_BOTTOM,
            self.label,
            semibold(13.5),
            color,
        );
        let muted = if self.look == Look::Main {
            tint(p.on_accent)
        } else {
            tint(p.muted)
        };
        let small = FontId::proportional(12.0);
        painter.text(
            left + vec2(0.0, 1.0),
            Align2::LEFT_TOP,
            detail,
            small.clone(),
            muted,
        );
        if let Some(key) = self.key {
            let at = rect.right_center() - vec2(12.0, 0.0);
            painter.text(at, Align2::RIGHT_CENTER, key, small, muted);
        }
        describe(&response, |node| node.set_description(detail));
        response
    }

    fn begin(&self, ui: &mut Ui, size: Vec2) -> (Rect, Response, &'static Palette, Color32) {
        let p = current(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, ui.is_enabled(), self.name);
            info.selected = self.selected;
            info
        });
        if let Some(key) = self.key {
            describe(&response, |node| node.set_keyboard_shortcut(key));
        }
        let on = self.selected == Some(true);
        let hot = response.hovered() || response.has_focus();
        let (fill, border, text) = match self.look {
            Look::Main => {
                let fill = if hot {
                    tint(pressed(p))
                } else {
                    tint(p.accent)
                };
                (fill, fill, tint(p.on_accent))
            }
            _ if on => (tint(p.hover), tint(p.accent), tint(p.text)),
            _ if hot => (tint(p.hover), tint(edge(p)), tint(p.text)),
            Look::Outlined => (tint(p.surface), tint(edge(p)), tint(p.text)),
            Look::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, tint(p.text)),
        };
        let painter = ui.painter();
        let line = if on { 1.5 } else { 1.0 };
        painter.rect(
            rect,
            RADIUS,
            fill,
            Stroke::new(line, border),
            StrokeKind::Inside,
        );
        if on {
            chosen_mark(ui, rect, p);
        }
        show_focus(ui, &response, rect);
        (rect, response, p, text)
    }

    fn icon_at(&self, ui: &Ui, rect: Rect, p: &Palette) {
        match self.look {
            Look::Main => icons::paint_in(ui.painter(), rect, self.icon, tint(p.on_accent)),
            _ => icons::paint(ui.painter(), rect, self.icon, p),
        }
    }
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE);
    galley.size().x
}

/// Adds what `WidgetInfo` cannot say.
pub fn describe(response: &Response, add: impl FnOnce(&mut accesskit::Node)) {
    response.ctx.accesskit_node_builder(response.id, add);
}

/// The bar under what is chosen, so that colour is not the only sign.
pub fn chosen_mark(ui: &Ui, rect: Rect, p: &Palette) {
    let bar = Rect::from_min_max(
        pos2(rect.left() + 7.0, rect.bottom() - 4.0),
        pos2(rect.right() - 7.0, rect.bottom() - 1.5),
    );
    ui.painter().rect_filled(bar, 1.0, tint(p.accent));
}

/// The ring around what has the keyboard. Scrolls to it when it is out of sight.
pub fn show_focus(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        focus_ring(ui, rect, current(ui.ctx()));
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

pub fn focus_ring(ui: &Ui, rect: Rect, p: &Palette) {
    let ring = Stroke::new(
        2.0,
        if ui.is_enabled() {
            tint(p.text)
        } else {
            tint(p.muted)
        },
    );
    ui.painter()
        .rect_stroke(rect.expand(1.0), RADIUS + 1, ring, StrokeKind::Inside);
}

/// A titled message with an icon, for problems that need an action below it.
pub fn callout(ui: &mut Ui, icon: Icon, title: &str, body: &str, actions: impl FnOnce(&mut Ui)) {
    let p = current(ui.ctx());
    egui::Frame::new()
        .fill(tint(p.surface))
        .stroke(Stroke::new(
            1.0,
            if icon == Icon::Warning {
                tint(p.warn)
            } else {
                tint(p.border)
            },
        ))
        .corner_radius(RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                icons::paint(ui.painter(), rect, icon, p);
                ui.vertical(|ui| {
                    let title = egui::RichText::new(title).font(semibold(13.5));
                    announce(&ui.label(title.color(tint(p.text))));
                    if !body.is_empty() {
                        announce(&ui.label(egui::RichText::new(body).color(tint(p.text))));
                    }
                    ui.horizontal_wrapped(actions);
                });
            });
        });
}
