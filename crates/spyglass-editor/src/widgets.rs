//! Painted controls: each has a focus ring, an accessible name and a tooltip.
use crate::icons::{self, Icon};
use egui::{
    pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::document::Color;
use spyglass_ui_model::palette::{mix, palette, Palette, Rgb};

const RADIUS: u8 = 5;
pub const ROW: f32 = 28.0;

pub fn tint([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The edge of a button or field: at least 3 to 1 on every background. The border colour itself is
/// only for lines that may be missed.
pub fn edge(p: &Palette) -> Rgb {
    p.edge()
}

pub fn ink([r, g, b, a]: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn colors(ui: &Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

/// The studio installs a semibold font under this name. It is the font of the renderer.
pub fn semibold(ui: &Ui, size: f32) -> FontId {
    let family = FontFamily::Name("semibold".into());
    if ui.fonts(|f| f.definitions().families.contains_key(&family)) {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

pub fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    ui.painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE)
        .size()
        .x
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Quiet,
    Outlined,
    /// The one main action.
    Main,
}

pub struct Button<'a> {
    pub icon: Option<Icon>,
    pub label: &'a str,
    /// Spoken name, when the label is empty or says too little.
    pub name: &'a str,
    pub tip: &'a str,
    pub key: &'a str,
    pub look: Look,
    pub selected: Option<bool>,
}

impl<'a> Button<'a> {
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon: Some(icon),
            label,
            name: label,
            tip: "",
            key: "",
            look: Look::Quiet,
            selected: None,
        }
    }
    pub fn text(label: &'a str) -> Self {
        Self {
            icon: None,
            ..Self::new(Icon::Menu, label)
        }
    }
    pub fn name(self, name: &'a str) -> Self {
        Self { name, ..self }
    }
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }
    pub fn key(self, key: &'a str) -> Self {
        Self { key, ..self }
    }
    pub fn look(self, look: Look) -> Self {
        Self { look, ..self }
    }
    pub fn selected(self, on: bool) -> Self {
        Self {
            selected: Some(on),
            ..self
        }
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        let icon = if self.icon.is_some() { 16.0 } else { 0.0 };
        match text_width(ui, self.label, 13.0) {
            0.0 => ROW,
            text if icon > 0.0 => 8.0 + icon + 5.0 + text + 9.0,
            text => text + 16.0,
        }
    }

    /// One line: icon, then label.
    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(self.width(ui), ROW);
        let (rect, response, color) = self.begin(ui, size);
        let mut x = rect.left() + 8.0;
        if let Some(icon) = self.icon {
            let left = if self.label.is_empty() {
                rect.center().x - 8.0
            } else {
                x
            };
            let area = Rect::from_min_size(pos2(left, rect.center().y - 8.0), Vec2::splat(16.0));
            self.icon_in(ui, area, icon);
            x += 21.0;
        }
        let at = pos2(x, rect.center().y);
        let font = FontId::proportional(13.0);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, self.label, font, color);
        self.end(response)
    }

    /// The icon above the label, for the tool row.
    pub fn show_tall(self, ui: &mut Ui) -> Response {
        let size = vec2(tall_width(ui, self.label), 44.0);
        let (rect, response, color) = self.begin(ui, size);
        if let Some(icon) = self.icon {
            let area =
                Rect::from_center_size(pos2(rect.center().x, rect.top() + 15.0), Vec2::splat(18.0));
            self.icon_in(ui, area, icon);
        }
        let at = pos2(rect.center().x, rect.bottom() - 4.5);
        let font = FontId::proportional(12.0);
        ui.painter()
            .text(at, Align2::CENTER_BOTTOM, self.label, font, color);
        self.end(response)
    }

    fn icon_in(&self, ui: &Ui, rect: Rect, icon: Icon) {
        let p = colors(ui);
        let color = match self.look {
            Look::Main => tint(p.on_accent),
            _ => tint(icons::colour(icon, p)),
        };
        let color = if ui.is_enabled() {
            color
        } else {
            color.gamma_multiply(0.45)
        };
        icons::paint_in(ui.painter(), rect, icon, color);
    }

    fn begin(&self, ui: &mut Ui, size: Vec2) -> (Rect, Response, Color32) {
        let p = colors(ui);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, ui.is_enabled(), self.name);
            info.selected = self.selected;
            info
        });
        let on = self.selected == Some(true);
        let hot = ui.is_enabled() && (response.hovered() || response.has_focus());
        let (fill, border, text) = match self.look {
            Look::Main => {
                let part = if hot { 0.15 } else { 0.0 };
                let fill = tint(mix(p.accent, p.text, part));
                (fill, fill, tint(p.on_accent))
            }
            _ if on => (tint(p.hover), tint(p.accent), tint(p.text)),
            _ if hot => (tint(p.hover), tint(edge(p)), tint(p.text)),
            Look::Outlined => (tint(p.surface), tint(edge(p)), tint(p.text)),
            Look::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, tint(p.text)),
        };
        let text = if ui.is_enabled() {
            text
        } else {
            tint(p.muted).gamma_multiply(0.7)
        };
        let line = Stroke::new(if on { 1.5 } else { 1.0 }, border);
        ui.painter()
            .rect(rect, RADIUS, fill, line, StrokeKind::Inside);
        if on {
            chosen_mark(ui, rect, p);
        }
        show_focus(ui, &response, rect);
        (rect, response, text)
    }

    fn end(&self, response: Response) -> Response {
        response.ctx.accesskit_node_builder(response.id, |node| {
            if !self.key.is_empty() {
                node.set_keyboard_shortcut(self.key);
            }
            if !self.tip.is_empty() {
                node.set_description(self.tip);
            }
        });
        let title = match (self.name, self.key) {
            (name, "") => name.to_owned(),
            (name, key) => format!("{name} ({key})"),
        };
        let tip = match self.tip {
            "" if self.key.is_empty() && self.name == self.label => return response,
            "" => title,
            tip => format!("{title}\n{tip}"),
        };
        response
            .on_hover_text(tip.clone())
            .on_disabled_hover_text(tip)
    }
}

pub fn tall_width(ui: &Ui, label: &str) -> f32 {
    (text_width(ui, label, 12.0) + 10.0).max(40.0).ceil()
}

/// The bar under what is chosen, so that colour is not the only sign.
fn chosen_mark(ui: &Ui, rect: Rect, p: &Palette) {
    let bar = Rect::from_min_max(
        pos2(rect.left() + 6.0, rect.bottom() - 4.0),
        pos2(rect.right() - 6.0, rect.bottom() - 1.5),
    );
    ui.painter().rect_filled(bar, 1.0, tint(p.accent));
}

/// Scrolls to what has the keyboard as well, when it is out of sight.
fn show_focus(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        focus_ring(ui, rect);
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

fn focus_ring(ui: &Ui, rect: Rect) {
    let ring = Stroke::new(2.0, tint(colors(ui).text));
    ui.painter()
        .rect_stroke(rect.expand(1.0), RADIUS + 1, ring, StrokeKind::Inside);
}

/// A small square choice with its own drawing, such as a colour or a line width.
pub fn choice(
    ui: &mut Ui,
    name: &str,
    on: bool,
    paint: impl FnOnce(&Ui, Rect, &Palette),
) -> Response {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, ROW), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, ui.is_enabled(), name);
        info.selected = Some(on);
        info
    });
    let hot = response.hovered() || response.has_focus();
    if on || hot {
        let border = if on { p.accent } else { edge(p) };
        let line = Stroke::new(if on { 1.5 } else { 1.0 }, tint(border));
        ui.painter()
            .rect(rect, RADIUS, tint(p.hover), line, StrokeKind::Inside);
    }
    paint(ui, rect, p);
    if on {
        chosen_mark(ui, rect, p);
    }
    show_focus(ui, &response, rect);
    response.on_hover_text(name)
}

pub fn swatch(ui: &mut Ui, name: &str, color: Color, on: bool) -> Response {
    choice(ui, name, on, |ui, rect, p| {
        let line = Stroke::new(1.0, tint(edge(p)));
        ui.painter().circle(rect.center(), 8.5, ink(color), line);
    })
}

/// A thin line between groups.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(7.0, ROW), Sense::hover());
    let line = Stroke::new(1.0, tint(colors(ui).border));
    ui.painter()
        .vline(rect.center().x, rect.shrink(4.0).y_range(), line);
}
