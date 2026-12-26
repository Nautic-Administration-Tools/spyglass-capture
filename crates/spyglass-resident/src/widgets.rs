//! Buttons with text, icon, key, focus ring and accessible name.
use crate::{
    canvas::{Area, Canvas},
    text::Weight,
};
use spyglass_ui_model::{
    icons::Icon,
    palette::{mix, Palette, Rgb},
};

pub const RADIUS: f32 = 5.0;

/// Something the user can press. `T` says what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Control<T> {
    pub action: T,
    /// In points of its window.
    pub area: Area,
    /// Read aloud by a screen reader.
    pub name: String,
    pub selected: Option<bool>,
}

/// Which control the mouse is on and which has the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attention {
    pub hover: Option<usize>,
    pub focus: Option<usize>,
}

impl Attention {
    /// Tab and Shift+Tab.
    pub fn step(&mut self, count: usize, back: bool) {
        self.focus = match (self.focus, back) {
            _ if count == 0 => None,
            (None, false) => Some(0),
            (None, true) => Some(count - 1),
            (Some(i), false) => (i + 1 < count).then_some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
    }
}

pub fn at<T>(controls: &[Control<T>], x: f32, y: f32) -> Option<usize> {
    controls.iter().position(|c| c.area.contains(x, y))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// No border until the pointer is on it.
    Quiet,
    Outlined,
    /// The one main action.
    Main,
}

pub struct Button<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub key: Option<&'a str>,
    pub look: Look,
    pub selected: bool,
}

const LABEL: f32 = 13.0;
const KEY: f32 = 11.5;

impl Button<'_> {
    pub fn width(&self, canvas: &Canvas) -> f32 {
        let label = canvas.text_width(self.label, LABEL, Weight::Regular);
        (8.0 + 16.0 + 6.0 + label + self.key_width(canvas) + 9.0).ceil()
    }

    fn key_width(&self, canvas: &Canvas) -> f32 {
        self.key.map_or(0.0, |k| {
            canvas.text_width(k, KEY, Weight::Regular) + 8.0 + 7.0
        })
    }

    /// One line: icon, label, key.
    pub fn draw(&self, canvas: &mut Canvas, area: Area, p: &Palette, hot: bool, focus: bool) {
        let ink = self.body(canvas, area, p, hot, focus);
        let icon = Area::new(area.x + 8.0, area.middle() - 8.0, 16.0, 16.0);
        self.paint_icon(canvas, icon, p);
        canvas.text(
            self.label,
            area.x + 30.0,
            area.middle(),
            LABEL,
            Weight::Regular,
            ink,
        );
        if let Some(key) = self.key {
            let width = self.key_width(canvas) - 7.0;
            let cap = Area::new(area.right() - 8.0 - width, area.middle() - 8.0, width, 16.0);
            let (line, ink) = match self.look {
                Look::Main => (mix(p.accent, p.on_accent, 0.6), p.on_accent),
                _ => (p.border, p.muted),
            };
            canvas.outline(cap, 3.0, 1.0, line);
            canvas.text_centred(key, cap, KEY, Weight::Regular, ink);
        }
    }

    /// Icon above the label, for a row of equal buttons.
    pub fn draw_stacked(
        &self,
        canvas: &mut Canvas,
        area: Area,
        p: &Palette,
        hot: bool,
        focus: bool,
    ) {
        let ink = self.body(canvas, area, p, hot, focus);
        let icon = Area::new(area.x + area.w / 2.0 - 8.0, area.y + 6.0, 16.0, 16.0);
        self.paint_icon(canvas, icon, p);
        let label = Area::new(area.x, area.y + 25.0, area.w, 14.0);
        canvas.text_centred(self.label, label, 12.0, Weight::Regular, ink);
    }

    fn body(&self, canvas: &mut Canvas, area: Area, p: &Palette, hot: bool, focus: bool) -> Rgb {
        let (fill, border, ink) = match self.look {
            Look::Main => {
                let fill = if hot {
                    mix(p.accent, p.text, 0.15)
                } else {
                    p.accent
                };
                (Some(fill), None, p.on_accent)
            }
            _ if self.selected => (Some(p.hover), Some(p.accent), p.text),
            _ if hot => (Some(p.hover), Some(p.edge()), p.text),
            Look::Outlined => (Some(p.surface), Some(p.edge()), p.text),
            Look::Quiet => (None, None, p.text),
        };
        if let Some(fill) = fill {
            canvas.fill(area, RADIUS, fill);
        }
        if let Some(border) = border {
            canvas.outline(area, RADIUS, if self.selected { 1.5 } else { 1.0 }, border);
        }
        if focus {
            canvas.outline(area.shrink(-2.0), RADIUS + 2.0, 2.0, p.text);
        }
        ink
    }

    fn paint_icon(&self, canvas: &mut Canvas, area: Area, p: &Palette) {
        match self.look {
            Look::Main => canvas.icon_in(area, self.icon, p.on_accent),
            _ => canvas.icon(area, self.icon, p),
        }
    }
}

/// How wide a chip is for a label of this width, with or without room for the tick.
pub fn chip_width(label: f32, tick: bool) -> f32 {
    (label + if tick { 34.0 } else { 16.0 }).ceil()
}

/// A small switch or choice. `on` has an accent border and fill, and a switch also a tick. `quiet`
/// greys out what cannot be used now.
#[allow(clippy::too_many_arguments)]
pub fn chip(
    canvas: &mut Canvas,
    area: Area,
    label: &str,
    p: &Palette,
    on: bool,
    tick: bool,
    hot: bool,
    focus: bool,
    quiet: bool,
) {
    let fill = match () {
        _ if on => mix(p.surface, p.accent, 0.16),
        _ if hot => p.hover,
        _ => p.surface,
    };
    canvas.fill(area, RADIUS, fill);
    let (width, line) = match on {
        true => (1.5, p.accent),
        false => (1.0, p.edge()),
    };
    canvas.outline(area, RADIUS, width, line);
    if focus {
        canvas.outline(area.shrink(-2.0), RADIUS + 2.0, 2.0, p.text);
    }
    let ink = if quiet { p.muted } else { p.text };
    if !tick {
        canvas.text_centred(label, area, 12.5, Weight::Regular, ink);
        return;
    }
    let mark = Area::new(area.x + 8.0, area.middle() - 7.0, 14.0, 14.0);
    match on {
        true => canvas.icon_in(mark, Icon::Check, p.accent),
        false => canvas.outline(mark.shrink(1.5), 2.0, 1.0, p.muted),
    }
    canvas.text(
        label,
        area.x + 26.0,
        area.middle(),
        12.5,
        Weight::Regular,
        ink,
    );
}

/// The small cross in a corner.
pub fn draw_close(canvas: &mut Canvas, area: Area, p: &Palette, hot: bool, focus: bool) {
    if hot {
        canvas.fill(area, RADIUS, p.hover);
    }
    if focus {
        canvas.outline(area, RADIUS, 2.0, p.text);
    }
    let icon = Area::new(area.x + area.w / 2.0 - 6.0, area.middle() - 6.0, 12.0, 12.0);
    canvas.icon(icon, Icon::Close, p);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_walks_through_and_leaves() {
        let mut a = Attention::default();
        let mut seen = vec![];
        for _ in 0..4 {
            a.step(3, false);
            seen.push(a.focus);
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), None]);
        a.step(3, true);
        assert_eq!(a.focus, Some(2));
        a.step(0, false);
        assert_eq!(a.focus, None);
    }
}
