//! The mode bar at the top of the overlay. Every mode has a text label and a key.
use crate::{
    blit::Sprite,
    canvas::{Area, Canvas},
    text::{Fonts, Weight},
    widgets::{Attention, Button, Control, Look},
};
use spyglass_core::{keyboard::Keyboard, Rect};
use spyglass_ui_model::{
    commands::{self, Available, Command, CommandId, Group},
    flow::mode_of,
    icons::Icon,
    palette::Palette,
    selection::{Input, Mode, Selector},
};

const TOP: f32 = 16.0;
const SHADOW: f32 = 12.0;
const BUTTON: f32 = 28.0;
const PADDING: f32 = 8.0;
const GAP: f32 = 4.0;
const HINT: f32 = 20.0;
/// Room for the line between the modes and Cancel.
const LINE: f32 = 9.0;
/// Smallest distance to the sides of the screen.
const EDGE: f32 = 4.0;

pub fn modes(available: Available) -> impl Iterator<Item = (&'static Command, Mode)> {
    commands::in_group(Group::Capture, available).filter_map(|c| Some((c, mode_of(c.id)?)))
}

/// Captures that need no selection. One monitor alone is the same as the full screen.
fn direct(available: Available, monitors: usize) -> impl Iterator<Item = &'static Command> {
    commands::in_group(Group::Capture, available)
        // Audio is not a capture of the screen, and its window would cover the overlay.
        .filter(|c| mode_of(c.id).is_none() && c.id != CommandId::RecordAudio)
        .filter(move |c| c.id != CommandId::CaptureAllScreens || monitors > 1)
}

/// The command behind a key without modifiers.
pub fn local(text: &str, available: Available, monitors: usize) -> Option<Input> {
    let is = |c: &Command| {
        c.local_key
            .is_some_and(|k| text.eq_ignore_ascii_case(&k.to_string()))
    };
    let mode = modes(available).find(|(c, _)| is(c));
    let other = || direct(available, monitors).find(|c| is(c));
    mode.map(|(_, mode)| Input::SetMode(mode))
        .or_else(|| other().map(|c| Input::Run(c.id)))
}

/// Everything that changes the picture of the bar.
pub type Key = (usize, Mode, bool, Attention);

pub struct Bar {
    pub monitor: usize,
    /// The card in window pixels. Clicks on it never reach the selection.
    pub area: Rect,
    /// In points of the window.
    pub controls: Vec<Control<Input>>,
    card: Area,
    scale: f32,
    mode: Mode,
    adjusting: bool,
    available: Available,
    monitors: usize,
}

/// The buttons in order: label, icon, key, spoken name, action.
fn buttons(
    mode: Mode,
    adjusting: bool,
    available: Available,
    monitors: usize,
) -> Vec<(Button<'static>, &'static str, Input)> {
    let quiet = |icon, label, key, selected| Button {
        icon,
        label,
        key,
        look: Look::Quiet,
        selected,
    };
    let key = |c: &Command| match c.local_key {
        Some('R') => Some("R"),
        Some('W') => Some("W"),
        Some('F') => Some("F"),
        Some('T') => Some("T"),
        Some('L') => Some("L"),
        Some('A') => Some("A"),
        Some('D') => Some("D"),
        Some('V') => Some("V"),
        _ => None,
    };
    let modes = modes(available).map(|(c, m)| {
        let button = quiet(c.icon, c.short, key(c), m == mode);
        (button, c.label, Input::SetMode(m))
    });
    let others = direct(available, monitors).map(|c| {
        let button = quiet(c.icon, c.short, key(c), false);
        (button, c.label, Input::Run(c.id))
    });
    let mut out: Vec<_> = modes.chain(others).collect();
    if adjusting {
        let (icon, label) = match mode {
            Mode::Text => (Icon::CaptureText, "Copy this text"),
            Mode::Video => (Icon::CaptureVideo, "Record this area"),
            _ => (Icon::Check, "Capture"),
        };
        let main = Button {
            icon,
            label,
            key: Some("Enter"),
            look: Look::Main,
            selected: false,
        };
        out.push((main, label, Input::Enter));
    }
    let help = commands::get(CommandId::OpenHelp);
    out.push((
        quiet(help.icon, help.short, None, false),
        help.label,
        Input::Run(help.id),
    ));
    out.push((
        quiet(Icon::Close, "Cancel", Some("Esc"), false),
        "Cancel",
        Input::Cancel,
    ));
    out
}

impl Bar {
    pub fn new(
        monitor: usize,
        screen: (u32, u32),
        scale: f32,
        selector: &Selector,
        available: Available,
        fonts: &Fonts,
    ) -> Self {
        let (mode, adjusting) = (selector.mode(), selector.is_adjusting());
        let ruler = Canvas::new(1.0, 1.0, scale, fonts);
        let monitors = selector.monitors().len();
        let buttons = buttons(mode, adjusting, available, monitors);
        let widths: Vec<f32> = buttons.iter().map(|(b, ..)| b.width(&ruler)).collect();
        let mode_count = modes(available).count() + direct(available, monitors).count();
        let before = |i: usize| if i == mode_count { LINE } else { 0.0 };
        // A portrait or strongly scaled monitor is too narrow for one row.
        let room = screen.0 as f32 / scale - 2.0 * (PADDING + EDGE);
        let mut rows: Vec<(usize, f32)> = Vec::new();
        for (i, w) in widths.iter().enumerate() {
            match rows.last_mut() {
                Some((_, row)) if *row + GAP + before(i) + w <= room => {
                    *row += GAP + before(i) + w;
                }
                _ => rows.push((i, *w)),
            }
        }
        let row = rows.iter().fold(0.0f32, |widest, (_, w)| widest.max(*w));
        let words = ruler.text_width(&hint(mode, adjusting, available), 12.0, Weight::Regular);
        let width = (row.max(words.min(room)) + 2.0 * PADDING).ceil();
        let lines = rows.len() as f32;
        let height = PADDING + BUTTON * lines + GAP * (lines - 1.0) + HINT + 6.0;
        let left = ((screen.0 as f32 / scale - width) / 2.0).max(0.0);
        let card = Area::new((left * scale).round() / scale, TOP, width, height);

        let (mut x, mut y) = (0.0, card.y + PADDING - 1.0 - BUTTON - GAP);
        let mut controls = Vec::new();
        for (i, ((_, name, action), w)) in buttons.iter().zip(widths).enumerate() {
            match rows.iter().find(|(first, _)| *first == i) {
                Some((_, row)) => {
                    x = card.x + (card.w - row) / 2.0;
                    y += BUTTON + GAP;
                }
                None => x += before(i),
            }
            controls.push(Control {
                action: *action,
                area: Area::new(x, y, w, BUTTON),
                name: (*name).to_owned(),
                selected: matches!(action, Input::SetMode(_))
                    .then_some(*action == Input::SetMode(mode)),
            });
            x += w + GAP;
        }
        let px = |v: f32| (v * scale).round();
        let area = Rect::new(
            px(card.x) as i32,
            px(card.y) as i32,
            px(card.w) as u32,
            px(card.h) as u32,
        );
        Self {
            monitor,
            area,
            controls,
            card,
            scale,
            mode,
            adjusting,
            available,
            monitors,
        }
    }

    pub fn key(&self, attention: Attention) -> Key {
        (self.monitor, self.mode, self.adjusting, attention)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        super::hit(&self.controls, x as f32 / self.scale, y as f32 / self.scale)
    }

    pub fn draw(&self, fonts: &Fonts, p: &Palette, attention: Attention) -> Sprite {
        let c = self.card;
        let (w, h) = (c.w + 2.0 * SHADOW, c.h + 2.0 * SHADOW);
        let mut canvas = Canvas::new(w, h, self.scale, fonts);
        // From window points to points of this picture.
        let to = |a: Area| Area::new(a.x - c.x + SHADOW, a.y - c.y + SHADOW, a.w, a.h);
        let card = to(c);
        canvas.shadow(card, 8.0, p.dark);
        canvas.fill(card, 8.0, p.window);
        canvas.outline(card, 8.0, 1.0, p.border);
        let buttons = buttons(self.mode, self.adjusting, self.available, self.monitors);
        let first_after_modes =
            modes(self.available).count() + direct(self.available, self.monitors).count();
        for (i, ((button, ..), control)) in buttons.iter().zip(&self.controls).enumerate() {
            let area = to(control.area);
            // At the start of a row there is nothing to separate.
            let same_row = i > 0 && self.controls[i - 1].area.y == control.area.y;
            if i == first_after_modes && same_row {
                let line = Area::new(area.x - 7.0, area.y + 4.0, 1.0, area.h - 8.0);
                canvas.fill(line, 0.0, p.border);
            }
            let (hot, focus) = (attention.hover == Some(i), attention.focus == Some(i));
            button.draw(&mut canvas, area, p, hot, focus);
        }
        let line = Area::new(card.x, card.bottom() - HINT - 4.0, card.w, HINT);
        let text = hint(self.mode, self.adjusting, self.available);
        canvas.text_centred(&text, line, 12.0, Weight::Regular, p.muted);
        let shadow = (SHADOW * self.scale).round() as i32;
        Sprite {
            x: self.area.x - shadow,
            y: self.area.y - shadow,
            pixmap: canvas.pixmap,
        }
    }
}

fn hint(mode: Mode, adjusting: bool, available: Available) -> String {
    let key = Keyboard::HERE.main_modifier();
    let text = match mode {
        _ if adjusting => "Drag the edges, or use the arrow keys. Shift moves by 10 pixels.",
        Mode::Region => {
            let window = if available.window_list {
                " or click a window"
            } else {
                ""
            };
            return format!("Drag an area{window}. Hold {key} as you let go to adjust it.");
        }
        Mode::Video => "Drag the area to record, or click a window. F records a whole screen.",
        Mode::Text => "Drag around the text. It goes to the clipboard as plain text.",
        Mode::Window => "Click a window, or choose one with the arrow keys and press Enter.",
        Mode::FullScreen => "Click a screen, or choose one with the arrow keys and press Enter.",
    };
    text.to_owned()
}
