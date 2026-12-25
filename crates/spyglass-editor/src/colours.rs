//! "Another colour": a grid to choose from, and a field for people who have a code.
use crate::{
    editor::Editor,
    widgets::{choice, colors, edge, ink, tint},
};
use egui::{
    ecolor::HsvaGamma, Color32, Frame, Margin, Popup, PopupCloseBehavior, Response, RichText,
    Stroke, TextEdit, Ui,
};
use spyglass_core::document::Color;

const HUES: [(&str, f32); 9] = [
    ("red", 0.99),
    ("orange", 0.07),
    ("yellow", 0.135),
    ("lime", 0.24),
    ("green", 0.38),
    ("turquoise", 0.5),
    ("blue", 0.6),
    ("purple", 0.75),
    ("pink", 0.9),
];
/// Name, saturation and brightness.
const SHADES: [(&str, f32, f32); 5] = [
    ("Pale", 0.28, 1.0),
    ("Light", 0.55, 1.0),
    ("Bright", 0.88, 0.94),
    ("Dark", 0.9, 0.62),
    ("Very dark", 0.85, 0.34),
];
const GREYS: [(&str, u8); 5] = [
    ("White", 255),
    ("Light grey", 204),
    ("Grey", 140),
    ("Dark grey", 77),
    ("Black", 0),
];

fn shade(hue: f32, saturation: f32, brightness: f32) -> Color {
    let color = HsvaGamma {
        h: hue,
        s: saturation,
        v: brightness,
        a: 1.0,
    };
    let [r, g, b, _] = Color32::from(color).to_array();
    [r, g, b, 255]
}

fn code([r, g, b, _]: Color) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Six digits, with or without `#`.
fn parse(text: &str) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |i| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?, 255])
}

impl Editor {
    pub(crate) fn more_colors(&mut self, button: &Response, now: Option<Color>) {
        let popup = Popup::menu(button)
            .gap(4.0)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        if !popup.is_open() || button.clicked() {
            self.code = now.map(code).unwrap_or_default();
        }
        popup.show(|ui| {
            for (i, (name, saturation, brightness)) in SHADES.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (grey, level) = GREYS[i];
                    self.cell(ui, grey, [level, level, level, 255], now);
                    for (hue, at) in HUES {
                        let color = shade(at, saturation, brightness);
                        self.cell(ui, &format!("{name} {hue}"), color, now);
                    }
                });
            }
            ui.horizontal(|ui| {
                let label = RichText::new("Colour code").size(13.0);
                let label = ui.label(label.color(tint(colors(ui).muted)));
                let p = colors(ui);
                let frame = Frame::new()
                    .fill(tint(p.surface))
                    .stroke(Stroke::new(1.0, tint(edge(p))))
                    .corner_radius(4)
                    .inner_margin(Margin::symmetric(6, 3));
                let field = TextEdit::singleline(&mut self.code)
                    .frame(frame)
                    .desired_width(90.0)
                    .char_limit(9);
                if ui.add(field).labelled_by(label.id).changed() {
                    if let Some(color) = parse(&self.code) {
                        self.session.set_color(color);
                    }
                }
            });
        });
    }

    fn cell(&mut self, ui: &mut Ui, name: &str, color: Color, now: Option<Color>) {
        let cell = choice(ui, name, now == Some(color), |ui, rect, p| {
            let line = Stroke::new(1.0, tint(edge(p)));
            let area = rect.shrink2(egui::vec2(4.0, 5.0));
            ui.painter()
                .rect(area, 3.0, ink(color), line, egui::StrokeKind::Inside);
        });
        if cell.clicked() {
            self.session.set_color(color);
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_with_and_without_a_hash() {
        assert_eq!(parse(" #12ab9F "), Some([18, 171, 159, 255]));
        assert_eq!(parse("12ab9f").map(code).as_deref(), Some("#12AB9F"));
        for wrong in ["", "#12ab9", "#12ab9g", "#12é9f", "+12345", "rood"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
