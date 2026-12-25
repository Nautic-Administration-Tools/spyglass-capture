//! Captures that stay on top of all windows until the user closes them.
use crate::{
    app::UserEvent,
    blit::{Sprite, Target},
    canvas::{Area, Canvas},
    screen::{attributes, floating, Screen},
    text::Fonts,
    widgets::{draw_close, Control},
};
use anyhow::{Context, Result};
use spyglass_core::{Bitmap, Rect};
use spyglass_platform::Monitor;
use spyglass_ui_model::{flow::work::shrink, hooks::Capture, palette::Palette};
use std::time::{Duration, Instant};
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
};

const DOUBLE_CLICK: Duration = Duration::from_millis(450);

/// Near the upper left corner. Each new pin moves a little, so all stay visible.
pub fn place(monitor: &Monitor, count: usize, size: (u32, u32)) -> Rect {
    let a = monitor.area;
    let px = |points: f32| (points * monitor.scale) as u32;
    let start = px(32.0) + px(24.0) * (count % 8) as u32;
    let (width, height) = (size.0.max(px(36.0)), size.1.max(px(36.0)));
    let along = |start: u32, room: u32, size: u32| start.min(room.saturating_sub(size)) as i32;
    Rect::new(
        a.x + along(start, a.width, width),
        a.y + along(start, a.height, height),
        width,
        height,
    )
}

/// A new place for a pin that no monitor shows any more. `None` when it can stay.
pub fn back_on_screen(pin: Rect, monitors: &[Monitor]) -> Option<Rect> {
    let main = monitors.iter().find(|m| m.primary).or(monitors.first())?;
    let shown = monitors.iter().any(|m| m.area.intersect(&pin).is_some());
    (!shown).then(|| place(main, 0, (pin.width, pin.height)))
}

pub struct Pin {
    pub screen: Screen,
    image: Bitmap,
    cross: Sprite,
    control: Control<()>,
    scale: f32,
    accent: [u8; 3],
    hovered: bool,
    on_cross: bool,
    last_click: Option<Instant>,
}

impl Pin {
    /// `count` pins exist already.
    pub fn new(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        capture: &Capture,
        monitor: &Monitor,
        count: usize,
        palette: &Palette,
    ) -> Result<Self> {
        let full = capture
            .image
            .as_ref()
            .context("The capture is no longer in memory")?;
        let a = monitor.area;
        // Real size when it fits in 60% of the monitor. Only the shown pixels stay in memory.
        let image = shrink(full, a.width * 3 / 5, a.height * 3 / 5);
        let area = place(monitor, count, (image.width(), image.height()));
        let look = floating(attributes("Pinned capture", area));
        let screen = Screen::new(event_loop, look, proxy, area)?;
        let fonts = Fonts::none();
        let mut canvas = Canvas::new(24.0, 24.0, monitor.scale, &fonts);
        let whole = Area::new(0.0, 0.0, 24.0, 24.0);
        canvas.fill(whole, 5.0, palette.window);
        canvas.outline(whole, 5.0, 1.0, palette.border);
        draw_close(&mut canvas, whole, palette, false, false);
        let margin = (4.0 * monitor.scale) as i32;
        let x = area.width as i32 - canvas.pixmap.width() as i32 - margin;
        let place = |v: i32| v as f32 / monitor.scale;
        let mut pin = Self {
            control: Control {
                action: (),
                area: Area::new(place(x), place(margin), 24.0, 24.0),
                name: "Close the pinned capture".into(),
                selected: None,
            },
            cross: Sprite {
                x,
                y: margin,
                pixmap: canvas.pixmap,
            },
            screen,
            image,
            scale: monitor.scale,
            accent: palette.accent,
            hovered: false,
            on_cross: false,
            last_click: None,
        };
        pin.paint();
        Ok(pin)
    }

    fn paint(&mut self) {
        let Self {
            screen,
            image,
            cross,
            accent,
            hovered,
            ..
        } = self;
        let painted = screen.draw(None, |target: &mut Target, clip| {
            target.fill(target.bounds(), clip, [128; 3], 255);
            let whole = Rect::new(0, 0, image.width(), image.height());
            if let Some(part) = whole.intersect(&clip) {
                target.picture(image, (0, 0), Some(whole), part);
            }
            target.outline(target.bounds(), clip, 1, *accent, 255);
            if *hovered {
                target.sprite(cross, clip);
            }
        });
        if let Err(e) = painted {
            eprintln!("A pinned capture could not be painted: {e:#}");
        }
    }

    /// Call it when the monitors may have changed.
    pub fn follow_monitors(&self, monitors: &[Monitor]) {
        let size = self.screen.window.inner_size();
        let Ok(at) = self.screen.window.outer_position() else {
            return;
        };
        let now = Rect::new(at.x, at.y, size.width, size.height);
        if let Some(area) = back_on_screen(now, monitors) {
            self.screen.place(area);
        }
    }

    pub fn describe(&mut self) {
        let (control, scale) = (std::slice::from_ref(&self.control), self.scale);
        self.screen
            .adapter
            .update_if_active(|| crate::access::tree("Pinned capture", control, None, scale));
    }

    /// Returns true when the user closes it.
    pub fn event(&mut self, event: &WindowEvent) -> bool {
        self.screen
            .adapter
            .process_event(&self.screen.window, event);
        match event {
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::CloseRequested => return true,
            WindowEvent::CursorEntered { .. } => {
                self.hovered = true;
                self.paint();
            }
            WindowEvent::CursorLeft { .. } => {
                self.hovered = false;
                self.paint();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.on_cross = self
                    .cross
                    .area()
                    .contains(position.x as i32, position.y as i32);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => match button {
                MouseButton::Left if self.on_cross => return true,
                MouseButton::Left => {
                    let twice = self.last_click.is_some_and(|t| t.elapsed() < DOUBLE_CLICK);
                    if twice {
                        return true;
                    }
                    self.last_click = Some(Instant::now());
                    let _ = self.screen.window.drag_window();
                }
                MouseButton::Right => return true,
                _ => {}
            },
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let down = event.state == ElementState::Pressed;
                return down && event.logical_key == Key::Named(NamedKey::Escape);
            }
            _ => {}
        }
        false
    }
}
