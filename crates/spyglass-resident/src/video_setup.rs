//! The window before a video: sound, webcam, picture and countdown, then Record or Cancel. It
//! takes the keyboard, and like the recording bar it is left out of captures.
mod draw;

pub use draw::{draw, size};

use crate::{
    app::UserEvent,
    audio_view::clear_of,
    blit::Sprite,
    recording_view::{bar_place, frame_strips},
    screen::{attributes, floating, Screen},
    text::Fonts,
    widgets::{at, Control},
};
use anyhow::Result;
use spyglass_core::Rect;
use spyglass_platform::Monitor;
use spyglass_ui_model::{
    backend::NativeWindows,
    flow::{SetupAction, VideoSetup},
    palette::Palette,
};
use std::any::Any;
use tiny_skia::Pixmap;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
};

const TITLE: &str = "Spyglass record a video";

/// The window stays inside the part of the screen that the taskbar leaves free, also when the
/// scale of the monitor would make it too large. Returns the scale to draw with.
pub fn fitting_scale(free: Rect, scale: f32, width: f32, height: f32) -> f32 {
    scale
        .min(free.width as f32 / width)
        .min(free.height as f32 / height)
}

/// Beside the area as the recording bar is, and always inside `free`.
pub fn place(area: Rect, scale: f32, free: Rect, width: u32, height: u32) -> Rect {
    let near = bar_place(area, scale, free, width, height);
    let x = near.x.min(free.right() - width as i32).max(free.x);
    let y = near.y.min(free.bottom() - height as i32).max(free.y);
    Rect::new(x, y, width, height)
}

/// What a key does. Moves the focus, or returns the control that was chosen.
pub fn key(
    controls: &[Control<SetupAction>],
    focus: &mut Option<SetupAction>,
    pressed: &Key,
    shift: bool,
) -> Option<SetupAction> {
    let at = controls.iter().position(|c| Some(c.action) == *focus);
    let count = controls.len();
    let mut go = |back: bool| {
        let next = match (at, back) {
            _ if count == 0 => return,
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(i), false) => (i + 1) % count,
            (Some(i), true) => (i + count - 1) % count,
        };
        *focus = Some(controls[next].action);
    };
    match pressed {
        Key::Named(NamedKey::Tab) => go(shift),
        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => go(false),
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => go(true),
        Key::Named(NamedKey::Space) => return at.map(|i| controls[i].action),
        Key::Named(NamedKey::Enter) => {
            let cancels = *focus == Some(SetupAction::Cancel);
            return Some(match cancels {
                true => SetupAction::Cancel,
                false => SetupAction::Record,
            });
        }
        Key::Named(NamedKey::Escape) => return Some(SetupAction::Cancel),
        _ => {}
    }
    None
}

pub struct VideoSetupView {
    pub screen: Screen,
    pub controls: Vec<Control<SetupAction>>,
    /// Lives as long as the window.
    _frame: Option<Box<dyn Any>>,
    fonts: Fonts,
    scale: f32,
    palette: &'static Palette,
    shown: VideoSetup,
    hover: Option<usize>,
    focus: Option<SetupAction>,
    pressed: Option<usize>,
}

impl VideoSetupView {
    pub fn new(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        native: Option<&dyn NativeWindows>,
        monitor: &Monitor,
        others: &[Rect],
        shown: VideoSetup,
        palette: &'static Palette,
    ) -> Result<Self> {
        let fonts = Fonts::default();
        let free = native
            .and_then(|n| n.work_area(monitor).ok())
            .unwrap_or(monitor.area);
        let (width, height) = size(&shown, &fonts);
        let scale = fitting_scale(free, monitor.scale, width, height);
        let focus = Some(SetupAction::Record);
        let (pixmap, controls) = draw(&shown, None, focus, &fonts, palette, scale);
        let area = shown.target.area;
        let near = place(area, scale, free, pixmap.width(), pixmap.height());
        let place = clear_of(near, others, free, scale);
        let look = floating(attributes(TITLE, place));
        let screen = Screen::new(event_loop, look, proxy, place)?;
        let strips = frame_strips(area, monitor.scale, monitor.area);
        let frame = native.and_then(|n| n.red_strips(&strips).ok());
        let mut this = Self {
            screen,
            controls,
            _frame: frame,
            fonts,
            scale,
            palette,
            shown,
            hover: None,
            focus,
            pressed: None,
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
            eprintln!("The video window could not be painted: {e:#}");
        }
        self.describe();
    }

    pub fn describe(&mut self) {
        let (controls, scale) = (&self.controls, self.scale);
        let focus = controls.iter().position(|c| Some(c.action) == self.focus);
        self.screen
            .adapter
            .update_if_active(|| crate::access::tree(TITLE, controls, focus, scale));
    }

    fn paint(&mut self) {
        let (pixmap, controls) = draw(
            &self.shown,
            self.hover,
            self.focus,
            &self.fonts,
            self.palette,
            self.scale,
        );
        self.controls = controls;
        self.show(pixmap);
    }

    /// Draws again when something changed. The size stays as it is.
    pub fn update(&mut self, shown: &VideoSetup) {
        if *shown != self.shown {
            self.shown = shown.clone();
            self.pressed = None;
            self.paint();
        }
    }

    pub fn pressed_by_reader(&self, control: usize) -> Option<SetupAction> {
        self.controls.get(control).map(|c| c.action)
    }

    /// The control that was chosen, if any.
    pub fn event(&mut self, event: &WindowEvent, shift: bool) -> Option<SetupAction> {
        self.screen
            .adapter
            .process_event(&self.screen.window, event);
        let before = (self.hover, self.focus);
        let mut chosen = None;
        match event {
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::CursorLeft { .. } => self.hover = None,
            WindowEvent::CursorMoved { position, .. } => {
                let scale = f64::from(self.scale);
                let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                self.hover = at(&self.controls, x, y);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => self.pressed = self.hover,
                ElementState::Released => {
                    let start = self.pressed.take();
                    let index = start.filter(|_| start == self.hover);
                    chosen = index.and_then(|i| self.controls.get(i)).map(|c| c.action);
                }
            },
            // A held Enter from the choice of the area must not start the recording.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed && !event.repeat => {
                chosen = key(&self.controls, &mut self.focus, &event.logical_key, shift);
            }
            WindowEvent::CloseRequested => chosen = Some(SetupAction::Cancel),
            _ => {}
        }
        if before != (self.hover, self.focus) {
            self.paint();
        }
        chosen
    }
}

#[cfg(test)]
mod tests;
