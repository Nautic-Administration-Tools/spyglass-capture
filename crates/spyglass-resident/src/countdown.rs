//! The small window before a delayed capture: seconds left and a way to cancel. It never takes the
//! keyboard, so the menu that the user opens meanwhile stays open.
use crate::{
    app::UserEvent,
    blit::Sprite,
    canvas::{Area, Canvas},
    panel,
    screen::{attributes, floating, Screen},
    text::{Fonts, Weight},
    widgets::{Button, Control, Look},
};
use anyhow::Result;
use spyglass_core::Rect;
use spyglass_platform::Monitor;
use spyglass_ui_model::{icons::Icon, palette::Palette};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
};

const WIDTH: f32 = 392.0;
const HEIGHT: f32 = 68.0;
const RING: f32 = 44.0;
const TITLE: &str = "Capture in a moment";

pub struct Countdown {
    pub screen: Screen,
    ends: Instant,
    total: u32,
    /// The number on the screen.
    shown: u32,
    fonts: Fonts,
    control: Control<()>,
    video: bool,
    scale: f32,
    palette: &'static Palette,
    hovered: bool,
    pressed: bool,
}

/// Whole seconds, so the last one shown is 1.
fn seconds(left: Duration) -> u32 {
    left.as_millis().div_ceil(1000) as u32
}

pub fn draw(
    left: u32,
    total: u32,
    video: bool,
    hovered: bool,
    fonts: &Fonts,
    p: &Palette,
    scale: f32,
) -> (Pixmap, Control<()>) {
    let mut c = Canvas::new(WIDTH, HEIGHT, scale, fonts);
    let whole = Area::new(0.0, 0.0, WIDTH, HEIGHT);
    c.fill(whole, 0.0, p.window);
    c.outline(whole, 8.0, 1.0, p.border);

    let ring = Area::new(12.0, 12.0, RING, RING);
    let arc = |share: f32| -> Vec<(f32, f32)> {
        let steps = (64.0 * share).ceil() as usize;
        let radius = RING / 2.0 - 2.0;
        (0..=steps)
            .map(|i| {
                let turn = share * i as f32 / steps.max(1) as f32;
                let a = (turn * 360.0 - 90.0).to_radians();
                (
                    ring.x + RING / 2.0 + radius * a.cos(),
                    ring.middle() + radius * a.sin(),
                )
            })
            .collect()
    };
    c.polyline(&arc(1.0), 3.0, p.border);
    c.polyline(&arc(left as f32 / total.max(1) as f32), 3.0, p.accent);
    c.text_centred(&left.to_string(), ring, 18.0, Weight::Semibold, p.text);

    let unit = if left == 1 { "second" } else { "seconds" };
    let title = match video {
        true => format!("Recording in {left} {unit}"),
        false => format!("Capture in {left} {unit}"),
    };
    c.text(&title, 68.0, 25.0, 14.0, Weight::Semibold, p.text);
    let body = match video {
        true => "The capture key stops it again.",
        false => "Open the menu or window you need.",
    };
    c.text(body, 68.0, 44.0, 12.5, Weight::Regular, p.muted);

    let button = Button {
        icon: Icon::Close,
        label: "Cancel",
        key: None,
        look: Look::Outlined,
        selected: false,
    };
    let width = button.width(&c);
    let area = Area::new(WIDTH - 12.0 - width, 20.0, width, 28.0);
    button.draw(&mut c, area, p, hovered, false);
    let control = Control {
        action: (),
        area,
        name: match video {
            true => "Cancel the recording".into(),
            false => "Cancel the capture".into(),
        },
        selected: None,
    };
    (c.pixmap, control)
}

impl Countdown {
    pub fn new(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        monitor: &Monitor,
        work_area: Option<Rect>,
        total: u32,
        video: bool,
        palette: &'static Palette,
    ) -> Result<Self> {
        let fonts = Fonts::default();
        let (pixmap, control) = draw(total, total, video, false, &fonts, palette, monitor.scale);
        // The corner of the panel: menus and dialogs are seldom there.
        let place = panel::place(monitor, work_area, pixmap.width(), pixmap.height());
        let look = floating(attributes(TITLE, place)).with_active(false);
        let mut this = Self {
            screen: Screen::new(event_loop, look, proxy, place)?,
            ends: Instant::now() + Duration::from_secs(total.into()),
            total,
            shown: total,
            fonts,
            control,
            video,
            scale: monitor.scale,
            palette,
            hovered: false,
            pressed: false,
        };
        this.show(pixmap);
        Ok(this)
    }

    fn show(&mut self, pixmap: Pixmap) {
        let (sprite, window) = (Sprite { x: 0, y: 0, pixmap }, self.palette.window);
        let painted = self.screen.draw(None, |target, clip| {
            target.fill(target.bounds(), clip, window, 255);
            target.sprite(&sprite, clip);
        });
        if let Err(e) = painted {
            eprintln!("The countdown could not be painted: {e:#}");
        }
        self.describe();
    }

    fn paint(&mut self) {
        let (left, total, hovered) = (self.shown, self.total, self.hovered);
        let (fonts, p, scale) = (&self.fonts, self.palette, self.scale);
        let (pixmap, _) = draw(left, total, self.video, hovered, fonts, p, scale);
        self.show(pixmap);
    }

    pub fn describe(&mut self) {
        let (control, scale) = (std::slice::from_ref(&self.control), self.scale);
        self.screen
            .adapter
            .update_if_active(|| crate::access::tree(TITLE, control, None, scale));
    }

    /// Shows the right number. Returns when to look again, or `None` when the time is over.
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        let left = self.ends.saturating_duration_since(now);
        let number = seconds(left);
        if number == 0 {
            return None;
        }
        if number != self.shown {
            self.shown = number;
            self.paint();
        }
        // One millisecond more, so the next look is just after the change.
        Some(left - Duration::from_secs(u64::from(number) - 1) + Duration::from_millis(1))
    }

    /// Returns true when the user cancels.
    pub fn event(&mut self, event: &WindowEvent) -> bool {
        self.screen
            .adapter
            .process_event(&self.screen.window, event);
        let before = self.hovered;
        let mut cancel = false;
        match event {
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::CloseRequested => return true,
            WindowEvent::CursorLeft { .. } => self.hovered = false,
            WindowEvent::CursorMoved { position, .. } => {
                let scale = f64::from(self.scale);
                let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                self.hovered = self.control.area.contains(x, y);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => self.pressed = self.hovered,
                // A click counts when it starts and ends on the button.
                ElementState::Released => {
                    cancel = std::mem::take(&mut self.pressed) && self.hovered;
                }
            },
            _ => {}
        }
        if before != self.hovered {
            self.paint();
        }
        cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_ui_model::palette::{DARK, LIGHT};

    #[test]
    fn every_number_is_shown_for_one_second() {
        let ms = Duration::from_millis;
        assert_eq!(
            [3000, 2999, 2001, 2000, 1, 0].map(|v| seconds(ms(v))),
            [3, 3, 3, 2, 1, 0]
        );
    }

    #[test]
    fn the_button_and_the_longest_text_fit() {
        let fonts = Fonts::default();
        for (p, scale) in [(&LIGHT, 1.0), (&DARK, 1.5)] {
            let (pixmap, control) = draw(60, 60, false, false, &fonts, p, scale);
            assert_eq!(pixmap.width(), (WIDTH * scale) as u32);
            let body = "Open the menu or window you need.";
            let words = fonts.width(body, 12.5 * scale, Weight::Regular) / scale;
            assert!(68.0 + words + 8.0 < control.area.x);
            assert!(control.area.right() < WIDTH && control.area.bottom() < HEIGHT);
        }
    }
}
