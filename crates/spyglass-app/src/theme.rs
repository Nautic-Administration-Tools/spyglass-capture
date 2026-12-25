//! The shared colours as egui styles, with spacing and fonts.
pub mod controls;
mod fonts;
pub mod icons;
pub mod widgets;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme,
};
use spyglass_ui_model::palette::{mix, palette, Palette, Rgb};

pub use spyglass_editor::edge;

pub const RADIUS: u8 = 5;
/// Group headings and button labels that must stand out.
pub const SEMIBOLD: &str = "semibold";

pub fn color([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The main button under the pointer or with the keyboard.
pub fn pressed(p: &Palette) -> Rgb {
    mix(p.accent, p.text, 0.15)
}

pub fn of(theme: Theme) -> &'static Palette {
    palette(theme == Theme::Dark)
}

pub fn current(ctx: &Context) -> &'static Palette {
    of(ctx.theme())
}

/// Fonts and both styles. Call once per context. `Context::set_theme` chooses light, dark or
/// "Same as Windows" (`ThemePreference::System`).
pub fn install(ctx: &Context) {
    fonts::install(ctx);
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| apply(style, of(theme)));
    }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

fn apply(style: &mut egui::Style, p: &Palette) {
    let font = |size| FontId::new(size, FontFamily::Proportional);
    style.text_styles = [
        (TextStyle::Small, font(11.5)),
        (TextStyle::Body, font(13.0)),
        (TextStyle::Button, font(13.0)),
        (TextStyle::Heading, semibold(17.0)),
        (
            TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.interact_size.y = 24.0;

    let radius = CornerRadius::same(RADIUS);
    let v = &mut style.visuals;
    *v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = color(p.base);
    v.window_fill = color(p.window);
    v.window_stroke = Stroke::new(1.0, color(p.border));
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = radius;
    v.faint_bg_color = color(p.surface);
    v.extreme_bg_color = if p.dark {
        color(p.base)
    } else {
        color(p.window)
    };
    v.weak_text_color = Some(color(p.muted));
    v.hyperlink_color = color(p.accent);
    v.warn_fg_color = color(p.warn);
    v.error_fg_color = color(p.bad);
    v.selection.bg_fill = color(p.accent).gamma_multiply(0.3);
    // Also the edge of a text field that has the keyboard.
    v.selection.stroke = Stroke::new(2.0, color(p.accent));
    v.popup_shadow = shadow(p);
    v.window_shadow = shadow(p);
    let w = &mut v.widgets;
    for (state, fill, border) in [
        (&mut w.noninteractive, color(p.window), color(p.border)),
        (&mut w.inactive, color(p.surface), color(edge(p))),
        (&mut w.hovered, color(p.hover), color(p.accent)),
        (&mut w.active, color(p.hover), color(p.accent)),
        (&mut w.open, color(p.hover), color(edge(p))),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.0, color(p.text));
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
}

pub fn shadow(p: &Palette) -> Shadow {
    let alpha = if p.dark { 130 } else { 60 };
    Shadow {
        offset: [0, 2],
        blur: 10,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_ui_model::palette::{DARK, LIGHT};

    #[test]
    fn both_styles_are_installed() {
        let ctx = Context::default();
        install(&ctx);
        let fill = |theme| ctx.style_of(theme).visuals.window_fill;
        assert_eq!(fill(Theme::Light), color(LIGHT.window));
        assert_eq!(fill(Theme::Dark), color(DARK.window));
        assert_eq!(ctx.style_of(Theme::Dark).spacing.interact_size.y, 24.0);
        // A text field without text is only its edge.
        let line = |theme| ctx.style_of(theme).visuals.widgets.inactive.bg_stroke.color;
        assert_eq!(line(Theme::Light), color(edge(&LIGHT)));
    }
}
