//! The panel at the right: ready-made looks, colour, size and the other settings of the tool or the
//! selected shape, and the effects.
use crate::{
    bars::{done_button, note, GAP},
    editor::{Editor, EditorAction},
    icons::{self, Icon},
    tools::{nearest, Kind, Tool, COLORS, COVERS, MARKERS, STEP_NAMES, TEXT_NAMES, WIDTH_NAMES},
    widgets::{choice, colors, ink, semibold, swatch, tint, Button, Look},
};
use egui::{
    vec2, Align2, Color32, FontId, Label, Popup, Rect, Response, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::document::{Color, Cover};
use spyglass_ui_model::{icons::Icon as Shared, palette::Palette};

const SAFE: &str = "Safe for passwords and names.";
const UNSAFE: &str = "Not safe for secrets. Use Solid.";
/// Ready-made looks in one row.
const ACROSS: usize = 3;
const STYLE: f32 = 34.0;

/// A ready-made look: one click sets all of it.
#[derive(Clone, Copy)]
struct Preset {
    color: Color,
    /// Place in the sizes of the kind.
    size: usize,
    cover: Cover,
}

impl Editor {
    pub(crate) fn properties(&mut self, ui: &mut Ui) {
        if let Some((number, name)) = self.tab {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let own = Button::new(Icon::Menu, "Properties").selected(true);
                own.tip("Colour, thickness and effects.").show(ui);
                let other = Button::new(Icon::Shared(Shared::CaptureText), name);
                let tip = "The words in this picture, what it shows, and its tags.";
                if other.tip(tip).show(ui).clicked() {
                    self.ask(EditorAction::Host(number));
                }
            });
            ui.add_space(4.0);
        }
        egui::ScrollArea::vertical()
            .id_salt("properties")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP + 2.0);
                if self.tool() == Tool::Crop {
                    self.crop_options(ui);
                } else {
                    self.shape_options(ui);
                }
                self.effect_menu(ui);
            });
    }

    fn shape_options(&mut self, ui: &mut Ui) {
        let Some(kind) = self.session.kind() else {
            title(ui, "Nothing selected");
            let text = if self.document().annotations.is_empty() {
                "Choose a tool above, then draw on the picture."
            } else {
                self.tool().hint()
            };
            return hint(ui, text);
        };
        let selected = self.session.selected().is_some();
        let noun = kind.noun();
        match selected {
            true => title(ui, &format!("Selected {noun}")),
            false => title(ui, &format!("Settings: {noun}")),
        }
        if self.session.typing().is_some() && done_button().show(ui).clicked() {
            self.session.finish_text();
        }
        section(ui, "Quick styles");
        self.presets(ui, kind);
        if kind == Kind::Hide {
            section(ui, "Cover");
            self.cover_options(ui);
        }
        if kind != Kind::Hide || self.session.cover() == Cover::Solid {
            section(ui, "Colour");
            self.color_options(ui, kind);
        }
        self.size_options(ui, kind);
        if kind.has_fill() {
            section(ui, "Fill");
            ui.horizontal(|ui| {
                for (icon, label, on) in [
                    (Icon::Outline, "Outline", false),
                    (Icon::Filled, "Filled", true),
                ] {
                    let button = Button::new(icon, label).selected(self.session.filled() == on);
                    if button.show(ui).clicked() {
                        self.session.set_filled(on);
                    }
                }
            });
        }
        if selected && self.session.typing().is_none() {
            section(ui, "Selection");
            // Two in a row: a button that can be off does not wrap by itself.
            let mut buttons = self.order_buttons().into_iter().peekable();
            while buttons.peek().is_some() {
                ui.horizontal(|ui| {
                    for (action, button, on) in buttons.by_ref().take(2) {
                        let button = button.look(Look::Outlined);
                        if ui.add_enabled_ui(on, |ui| button.show(ui)).inner.clicked() {
                            self.run(action);
                        }
                    }
                });
            }
        } else if !selected {
            hint(ui, self.tool().hint());
        }
    }

    fn presets(&mut self, ui: &mut Ui, kind: Kind) {
        let sizes = *self.session.sizes();
        let width = (ui.available_width() - GAP * (ACROSS - 1) as f32 - 4.0) / ACROSS as f32;
        let now = self.session.color();
        for row in presets(kind).chunks(ACROSS) {
            ui.horizontal(|ui| {
                for preset in row {
                    let size = match kind {
                        Kind::Text => Some(sizes.texts[preset.size]),
                        Kind::Step => Some(sizes.steps[preset.size]),
                        _ if kind.has_width() => Some(sizes.widths[preset.size]),
                        _ => None,
                    };
                    let on = match kind {
                        Kind::Hide => {
                            self.session.cover() == preset.cover
                                && (preset.cover != Cover::Solid || now == Some(preset.color))
                        }
                        _ => {
                            now == Some(preset.color)
                                && size.is_none_or(|s| s == self.session.thickness())
                        }
                    };
                    let name = preset_name(kind, *preset);
                    if tile(ui, width, &name, on, kind, *preset).clicked() {
                        if kind == Kind::Hide {
                            self.session.set_cover(preset.cover);
                        }
                        if kind != Kind::Hide || preset.cover == Cover::Solid {
                            self.session.set_color(preset.color);
                        }
                        if let Some(size) = size {
                            self.session.set_thickness(size);
                        }
                    }
                }
            });
        }
    }

    fn color_options(&mut self, ui: &mut Ui, kind: Kind) {
        let now = self.session.color();
        let offered = kind.colors();
        ui.horizontal_wrapped(|ui| {
            for (name, color) in offered {
                if swatch(ui, name, *color, now == Some(*color)).clicked() {
                    self.session.set_color(*color);
                }
            }
            let custom = now.filter(|c| offered.iter().all(|(_, o)| o != c));
            let button = choice(ui, "Another colour", custom.is_some(), |ui, rect, p| {
                wheel(ui, rect.center(), custom);
                if custom.is_none() {
                    let font = FontId::proportional(13.0);
                    let at = rect.center();
                    let painter = ui.painter();
                    painter.circle_filled(at, 5.0, tint(p.window));
                    painter.text(at, Align2::CENTER_CENTER, "+", font, tint(p.text));
                }
            });
            self.more_colors(&button, now);
        });
    }

    fn size_options(&mut self, ui: &mut Ui, kind: Kind) {
        let s = *self.session.sizes();
        let (sizes, names, heading): (&[f32], &[&str], &str) = match kind {
            Kind::Text => (&s.texts, &TEXT_NAMES, "Size"),
            Kind::Step => (&s.steps, &STEP_NAMES, "Size"),
            _ if kind.has_width() => (&s.widths, &WIDTH_NAMES, "Thickness"),
            _ => return,
        };
        section(ui, heading);
        let now = nearest(sizes, self.session.thickness());
        ui.horizontal(|ui| {
            for (i, (size, name)) in sizes.iter().zip(names).enumerate() {
                let clicked = choice(ui, name, now == Some(i), |ui, rect, p| {
                    let (at, ink) = (rect.center(), tint(p.text));
                    let painter = ui.painter();
                    match kind {
                        Kind::Text => {
                            let font = FontId::proportional([10.0, 13.0, 17.0, 21.0][i.min(3)]);
                            painter.text(at, Align2::CENTER_CENTER, "A", font, ink);
                        }
                        Kind::Step => {
                            painter.circle_filled(at, [4.0, 6.0, 8.5][i.min(2)], ink);
                        }
                        _ => {
                            let line = Stroke::new([1.5, 3.0, 6.0][i.min(2)], ink);
                            painter.line_segment([at - vec2(8.0, 0.0), at + vec2(8.0, 0.0)], line);
                        }
                    }
                });
                if clicked.clicked() {
                    self.session.set_thickness(*size);
                }
            }
        });
    }

    fn cover_options(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (cover, label, tip) in [
                (Cover::Solid, "Solid", "Replaces what is under it. Safe."),
                (
                    Cover::Pixelate,
                    "Pixelate",
                    "Looks hidden, but can sometimes be read back.",
                ),
                (
                    Cover::Blur,
                    "Blur",
                    "Looks hidden, but can sometimes be read back.",
                ),
            ] {
                let button = Button::text(label)
                    .tip(tip)
                    .selected(self.session.cover() == cover);
                if button.show(ui).clicked() {
                    self.session.set_cover(cover);
                }
            }
        });
        let p = colors(ui);
        if self.session.cover() == Cover::Solid {
            return hint(ui, SAFE);
        }
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 20.0), Sense::hover());
            let rect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
            icons::paint(ui.painter(), rect, Icon::Shared(Shared::Warning), p);
            let text = RichText::new(UNSAFE).color(tint(p.warn));
            note(ui, text, 0.0);
        });
    }

    fn crop_options(&mut self, ui: &mut Ui) {
        title(ui, "Crop");
        let area = self.session.frame();
        let size = format!("{} × {}", area.width, area.height);
        ui.label(RichText::new(size).color(tint(colors(ui).text)).strong());
        let cropped = self.document().crop.is_some();
        hint(
            ui,
            if cropped {
                "The dark part is left out. You can always change it back."
            } else {
                Tool::Crop.hint()
            },
        );
        ui.horizontal_wrapped(|ui| {
            let done = Button::new(Icon::Shared(Shared::Check), "Done")
                .look(Look::Outlined)
                .key("Enter");
            if done.show(ui).clicked() {
                self.session.set_tool(Tool::Select);
            }
            let remove = Button::text("Show everything")
                .look(Look::Outlined)
                .tip("Removes the crop. Nothing was lost.");
            if ui
                .add_enabled_ui(cropped, |ui| remove.show(ui))
                .inner
                .clicked()
            {
                self.session.remove_crop();
            }
        });
    }

    fn effect_menu(&mut self, ui: &mut Ui) {
        if self.effects.is_empty() {
            return;
        }
        section(ui, "Picture");
        let button = Button::new(Icon::Shared(Shared::Effects), "Effects")
            .look(Look::Outlined)
            .tip("Border, shadow and more. An effect makes a new capture.")
            .show(ui);
        let mut chosen = None;
        Popup::menu(&button).gap(4.0).show(|ui| {
            ui.set_min_width(150.0);
            // Plugins can add many.
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (id, label) in &self.effects {
                        if Button::text(label).show(ui).clicked() {
                            chosen = Some(id.clone());
                            ui.close();
                        }
                    }
                });
        });
        if let Some(id) = chosen {
            self.ask(EditorAction::Effect(id));
        }
    }
}

fn title(ui: &mut Ui, text: &str) {
    let text = RichText::new(text)
        .font(semibold(ui, 14.0))
        .color(tint(colors(ui).text));
    ui.add(Label::new(text).truncate().selectable(false));
}

fn section(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    let text = RichText::new(text).size(12.0).color(tint(colors(ui).muted));
    ui.add(Label::new(text).selectable(false));
}

/// Quiet help, over as many lines as it needs.
fn hint(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).size(13.0).color(tint(colors(ui).muted));
    ui.add(Label::new(text).wrap().selectable(false));
}

fn presets(kind: Kind) -> Vec<Preset> {
    let preset = |color, size| Preset {
        color,
        size,
        cover: Cover::Solid,
    };
    let [red, orange, yellow, green, blue, _, black, white] = COLORS.map(|c| c.1);
    match kind {
        Kind::Highlight => MARKERS.iter().map(|(_, c)| preset(*c, 0)).collect(),
        Kind::Hide => {
            let [black, navy, grey, white] = COVERS.map(|c| c.1);
            let mut all = vec![preset(black, 0), preset(navy, 0), preset(white, 0)];
            all.push(preset(grey, 0));
            for cover in [Cover::Pixelate, Cover::Blur] {
                all.push(Preset {
                    color: black,
                    size: 0,
                    cover,
                });
            }
            all
        }
        Kind::Text => vec![
            preset(red, 1),
            preset(black, 1),
            preset(blue, 1),
            preset(red, 2),
            preset(black, 2),
            preset(white, 2),
        ],
        Kind::Step => vec![
            preset(red, 1),
            preset(blue, 1),
            preset(black, 1),
            preset(red, 2),
            preset(green, 1),
            preset(orange, 1),
        ],
        _ => vec![
            preset(red, 1),
            preset(red, 2),
            preset(yellow, 2),
            preset(blue, 1),
            preset(green, 0),
            preset(black, 1),
        ],
    }
}

fn preset_name(kind: Kind, preset: Preset) -> String {
    let colour = kind
        .colors()
        .iter()
        .find(|c| c.1 == preset.color)
        .map_or("", |c| c.0)
        .to_lowercase();
    match (kind, preset.cover) {
        (Kind::Hide, Cover::Pixelate) => "Style: pixelated".into(),
        (Kind::Hide, Cover::Blur) => "Style: blurred".into(),
        (Kind::Text, _) => format!(
            "Style: {colour}, {} letters",
            TEXT_NAMES[preset.size].to_lowercase()
        ),
        (Kind::Step, _) => format!(
            "Style: {colour}, {} number",
            STEP_NAMES[preset.size].to_lowercase()
        ),
        _ if kind.has_width() => format!(
            "Style: {colour}, {} line",
            WIDTH_NAMES[preset.size].to_lowercase()
        ),
        _ => format!("Style: {colour}"),
    }
}

fn tile(ui: &mut Ui, width: f32, name: &str, on: bool, kind: Kind, preset: Preset) -> Response {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, STYLE), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, ui.is_enabled(), name);
        info.selected = Some(on);
        info
    });
    let hot = response.hovered() || response.has_focus();
    let line = match (on, hot) {
        (true, _) => Stroke::new(2.0, tint(p.accent)),
        (_, true) => Stroke::new(1.0, tint(p.edge())),
        _ => Stroke::new(1.0, tint(p.border)),
    };
    // Looks are drawn on a picture, so on a light ground in both themes.
    let ground = Color32::from_rgb(244, 247, 250);
    ui.painter().rect(rect, 5, ground, line, StrokeKind::Inside);
    paint_preset(ui, rect.shrink(8.0), kind, preset, p);
    if response.has_focus() {
        let ring = Stroke::new(2.0, tint(p.text));
        ui.painter()
            .rect_stroke(rect.expand(1.0), 6, ring, StrokeKind::Inside);
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response.on_hover_text(name)
}

fn paint_preset(ui: &Ui, area: Rect, kind: Kind, preset: Preset, p: &Palette) {
    let painter = ui.painter();
    let color = ink(preset.color);
    let width = [2.0, 3.5, 6.0][preset.size.min(2)];
    let line = Stroke::new(width, color);
    // White on the light ground needs an edge.
    let edge = Stroke::new(1.0, tint(p.edge()));
    let (a, b) = (area.left_bottom(), area.right_top());
    match kind {
        Kind::Arrow => {
            painter.line_segment([a, b], line);
            let back = (a - b).normalized() * 11.0;
            let side = vec2(-back.y, back.x) * 0.55;
            painter.add(egui::Shape::convex_polygon(
                vec![b, b + back + side, b + back - side],
                color,
                Stroke::NONE,
            ));
        }
        Kind::Line | Kind::Pen => {
            let c = area.center();
            let mid = [c - vec2(8.0, 7.0), c + vec2(8.0, 7.0)];
            let points = match kind {
                Kind::Pen => vec![a, mid[0], mid[1], b],
                _ => vec![a, b],
            };
            painter.add(egui::Shape::line(points, line));
        }
        Kind::Box => {
            painter.rect_stroke(area, 1, line, StrokeKind::Middle);
        }
        Kind::Ellipse => {
            painter.add(egui::Shape::ellipse_stroke(
                area.center(),
                area.size() / 2.0,
                line,
            ));
        }
        Kind::Highlight => {
            painter.rect_filled(area, 1, color);
            let text = Color32::from_rgb(22, 37, 61);
            let font = FontId::proportional(13.0);
            painter.text(area.center(), Align2::CENTER_CENTER, "Abc", font, text);
        }
        Kind::Text => {
            let size = [13.0, 16.0, 22.0, 26.0][preset.size.min(3)];
            if preset.color == [255, 255, 255, 255] {
                painter.rect_filled(area.expand(3.0), 2, Color32::from_rgb(22, 37, 61));
            }
            let font = semibold(ui, size);
            painter.text(area.center(), Align2::CENTER_CENTER, "Aa", font, color);
        }
        Kind::Step => {
            let radius = [8.0, 10.0, 13.0][preset.size.min(2)];
            painter.circle_filled(area.center(), radius, color);
            let font = semibold(ui, radius + 2.0);
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                "1",
                font,
                Color32::WHITE,
            );
        }
        Kind::Hide => match preset.cover {
            Cover::Solid => {
                painter.rect(area, 1, color, edge, StrokeKind::Inside);
            }
            cover => {
                let cell = vec2(area.width() / 6.0, area.height() / 3.0);
                for x in 0..6 {
                    for y in 0..3 {
                        let shade = match cover {
                            Cover::Pixelate => 90 + ((x * 5 + y * 11) % 7) * 18,
                            _ => 120 + (x + y) * 12,
                        };
                        let at = area.min + vec2(cell.x * x as f32, cell.y * y as f32);
                        let block = Rect::from_min_size(at, cell + Vec2::splat(0.5));
                        painter.rect_filled(block, 0, Color32::from_gray(shade as u8));
                    }
                }
            }
        },
    }
}

/// A ring of all colours. The middle shows the chosen one.
fn wheel(ui: &Ui, at: egui::Pos2, custom: Option<Color>) {
    let painter = ui.painter();
    let count = 24;
    let point = |i: usize, r: f32| {
        let a = std::f32::consts::TAU * i as f32 / count as f32;
        at + vec2(a.cos(), a.sin()) * r
    };
    for i in 0..count {
        let hue = i as f32 / count as f32;
        let color: Color32 = egui::ecolor::Hsva::new(hue, 0.85, 0.9, 1.0).into();
        let quad = vec![
            point(i, 5.0),
            point(i, 8.5),
            point(i + 1, 8.5),
            point(i + 1, 5.0),
        ];
        painter.add(egui::Shape::convex_polygon(quad, color, Stroke::NONE));
    }
    if let Some(color) = custom {
        painter.circle_filled(at, 6.0, ink(color));
    }
}
