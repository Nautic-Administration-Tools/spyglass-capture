//! What the user sees while recording: a small bar with the time and the buttons, and a red frame
//! around the recorded area. Both are left out of the video.
use crate::{
    app::UserEvent,
    audio_view::clear_of,
    blit::Sprite,
    canvas::{Area, Canvas},
    screen::{attributes, floating, Screen},
    text::{Fonts, Weight},
    widgets::{at, Button, Control, Look},
};
use anyhow::Result;
use spyglass_core::{recording::length_text, Rect};
use spyglass_platform::Monitor;
use spyglass_ui_model::{
    backend::NativeWindows,
    flow::{BarAction, Recording},
    icons::Icon,
    palette::Palette,
};
use std::any::Any;
use tiny_skia::Pixmap;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
};

pub const WIDTH: f32 = 360.0;
pub const HEIGHT: f32 = 44.0;
const TITLE: &str = "Spyglass recording";
const GAP: f32 = 6.0;
/// Between the bar and the area, and the strength of the frame, in points.
const AWAY: f32 = 8.0;
const FRAME: f32 = 3.0;

/// The part of a recording that changes the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub started: bool,
    pub paused: bool,
    pub asking: bool,
    pub stopping: bool,
    pub seconds: u64,
}

impl From<&Recording> for Shown {
    fn from(r: &Recording) -> Self {
        Self {
            started: r.started,
            paused: r.paused,
            asking: r.asking_discard,
            stopping: r.stopping,
            seconds: r.ms / 1000,
        }
    }
}

type Buttons = Vec<(Icon, &'static str, &'static str, BarAction, Look)>;

fn buttons(shown: Shown) -> Buttons {
    use BarAction::*;
    use Look::{Main, Outlined};
    if shown.stopping {
        return Vec::new();
    }
    if shown.asking {
        return vec![
            (
                Icon::Delete,
                "Discard",
                "Yes, discard the video",
                ReallyDiscard,
                Outlined,
            ),
            (Icon::Check, "Keep", "Keep recording", KeepRecording, Main),
        ];
    }
    let pause = match shown.paused {
        true => (Icon::Play, "Resume", "Resume recording", Resume, Outlined),
        false => (
            Icon::PauseRecording,
            "Pause",
            "Pause recording",
            Pause,
            Outlined,
        ),
    };
    vec![
        pause,
        (Icon::StopRecording, "Stop", "Stop and save", Stop, Main),
        (
            Icon::Delete,
            "Discard",
            "Discard the video",
            Discard,
            Outlined,
        ),
    ]
}

fn words(shown: Shown) -> String {
    if shown.asking {
        "Discard this video?".to_owned()
    } else if shown.stopping {
        "Saving the video…".to_owned()
    } else if !shown.started {
        "Starting…".to_owned()
    } else {
        length_text(shown.seconds * 1000)
    }
}

pub fn draw(
    shown: Shown,
    hover: Option<usize>,
    fonts: &Fonts,
    p: &Palette,
    scale: f32,
) -> (Pixmap, Vec<Control<BarAction>>) {
    let mut c = Canvas::new(WIDTH, HEIGHT, scale, fonts);
    let whole = Area::new(0.0, 0.0, WIDTH, HEIGHT);
    c.fill(whole, 0.0, p.window);
    c.outline(whole, 8.0, 1.0, p.border);
    let middle = HEIGHT / 2.0;
    let dot = if shown.paused { p.muted } else { p.bad };
    c.fill(Area::new(14.0, middle - 6.0, 12.0, 12.0), 6.0, dot);
    let words = words(shown);
    c.text(&words, 34.0, middle, 14.0, Weight::Semibold, p.text);

    let mut x = WIDTH - 8.0;
    let mut controls = Vec::new();
    for (icon, label, name, action, look) in buttons(shown).into_iter().rev() {
        let button = Button {
            icon,
            label,
            key: None,
            look,
            selected: false,
        };
        let width = button.width(&c);
        x -= width;
        let area = Area::new(x, middle - 14.0, width, 28.0);
        controls.push((
            button,
            Control {
                action,
                area,
                name: name.to_owned(),
                selected: None,
            },
        ));
        x -= GAP;
    }
    controls.reverse();
    for (i, (button, control)) in controls.iter().enumerate() {
        button.draw(&mut c, control.area, p, hover == Some(i), false);
    }
    let controls = controls.into_iter().map(|(_, c)| c).collect();
    (c.pixmap, controls)
}

/// Below the area when there is room, else above it, else inside at the bottom: it is left out of
/// the video anyway.
pub fn bar_place(area: Rect, scale: f32, free: Rect, width: u32, height: u32) -> Rect {
    let away = (AWAY * scale).round() as i32;
    let (w, h) = (width as i32, height as i32);
    let below = area.bottom() + away;
    let above = area.y - away - h;
    let y = if below + h <= free.bottom() {
        below
    } else if above >= free.y {
        above
    } else {
        area.bottom().min(free.bottom()) - h - away
    };
    let centred = area.x + (area.width as i32 - w) / 2;
    let x = centred.min(free.right() - w).max(free.x);
    Rect::new(x, y, width, height)
}

/// The strips around the area, only as far as they fit on its monitor. A side without room is
/// left out, so a whole screen has no frame.
pub fn frame_strips(area: Rect, scale: f32, screen: Rect) -> Vec<Rect> {
    let t = (FRAME * scale).round().max(2.0) as u32;
    let s = t as i32;
    let wide = area.width + 2 * t;
    [
        Rect::new(area.x - s, area.y - s, wide, t),
        Rect::new(area.x - s, area.bottom(), wide, t),
        Rect::new(area.x - s, area.y, t, area.height),
        Rect::new(area.right(), area.y, t, area.height),
    ]
    .into_iter()
    .filter_map(|strip| strip.intersect(&screen))
    .collect()
}

pub struct RecordingView {
    pub screen: Screen,
    pub controls: Vec<Control<BarAction>>,
    /// Lives as long as the recording.
    _frame: Option<Box<dyn Any>>,
    fonts: Fonts,
    pub place: Rect,
    /// The part of its screen that the taskbar leaves free.
    free: Rect,
    scale: f32,
    palette: &'static Palette,
    shown: Shown,
    hover: Option<usize>,
    pressed: Option<usize>,
}

impl RecordingView {
    pub fn new(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        native: Option<&dyn NativeWindows>,
        monitor: &Monitor,
        area: Rect,
        shown: Shown,
        palette: &'static Palette,
    ) -> Result<Self> {
        let fonts = Fonts::default();
        let (pixmap, controls) = draw(shown, None, &fonts, palette, monitor.scale);
        let free = native
            .and_then(|n| n.work_area(monitor).ok())
            .unwrap_or(monitor.area);
        let place = bar_place(area, monitor.scale, free, pixmap.width(), pixmap.height());
        let look = floating(attributes(TITLE, place)).with_active(false);
        let screen = Screen::new(event_loop, look, proxy, place)?;
        let strips = frame_strips(area, monitor.scale, monitor.area);
        // Without the frame the recording works all the same.
        let frame = native.and_then(|n| n.red_strips(&strips).ok());
        let mut this = Self {
            screen,
            controls,
            _frame: frame,
            fonts,
            place,
            free,
            scale: monitor.scale,
            palette,
            shown,
            hover: None,
            pressed: None,
        };
        this.show(pixmap);
        Ok(this)
    }

    /// Moves the bar above other windows of ours that it would cover.
    pub fn keep_clear(&mut self, others: &[Rect]) {
        self.place = clear_of(self.place, others, self.free, self.scale);
        self.screen.place(self.place);
    }

    fn show(&mut self, pixmap: Pixmap) {
        let (sprite, window) = (Sprite { x: 0, y: 0, pixmap }, self.palette.window);
        let painted = self.screen.draw(None, |target, clip| {
            target.fill(target.bounds(), clip, window, 255);
            target.sprite(&sprite, clip);
        });
        if let Err(e) = painted {
            eprintln!("The recording bar could not be painted: {e:#}");
        }
        self.describe();
    }

    pub fn describe(&mut self) {
        let (controls, scale) = (&self.controls, self.scale);
        self.screen
            .adapter
            .update_if_active(|| crate::access::tree(TITLE, controls, None, scale));
    }

    fn paint(&mut self) {
        let (pixmap, controls) = draw(
            self.shown,
            self.hover,
            &self.fonts,
            self.palette,
            self.scale,
        );
        self.controls = controls;
        self.show(pixmap);
    }

    /// Draws again when something changed.
    pub fn update(&mut self, shown: Shown) {
        if shown != self.shown {
            // Other buttons: what was under the pointer may be something else now.
            if (shown.asking, shown.stopping, shown.paused)
                != (self.shown.asking, self.shown.stopping, self.shown.paused)
            {
                self.pressed = None;
            }
            self.shown = shown;
            self.paint();
        }
    }

    /// The button that was clicked, if any.
    pub fn event(&mut self, event: &WindowEvent) -> Option<BarAction> {
        self.screen
            .adapter
            .process_event(&self.screen.window, event);
        let before = self.hover;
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
            // Alt+F4 stops and saves. Nothing is lost by closing.
            WindowEvent::CloseRequested => chosen = Some(BarAction::Stop),
            _ => {}
        }
        if before != self.hover {
            self.paint();
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_ui_model::palette::{DARK, LIGHT};

    #[test]
    fn every_state_of_the_bar_fits() {
        let fonts = Fonts::default();
        let long = Shown {
            started: true,
            paused: true,
            seconds: 36_000,
            ..Shown::default()
        };
        let asking = Shown {
            asking: true,
            ..long
        };
        for (shown, buttons) in [(long, 3), (asking, 2), (Shown::default(), 3)] {
            for (p, scale) in [(&LIGHT, 1.0), (&DARK, 2.0)] {
                let (pixmap, controls) = draw(shown, None, &fonts, p, scale);
                assert_eq!(pixmap.width(), (WIDTH * scale) as u32);
                assert_eq!(controls.len(), buttons);
                let words = fonts.width(&words(shown), 14.0 * scale, Weight::Semibold);
                assert!(34.0 + words / scale < controls[0].area.x, "{shown:?}");
            }
        }
    }

    #[test]
    fn the_bar_stays_outside_the_area_when_it_can() {
        let free = Rect::new(0, 0, 1920, 1040);
        let place = |area| bar_place(area, 1.0, free, 360, 44);
        assert_eq!(place(Rect::new(100, 100, 600, 400)).y, 508);
        assert_eq!(place(Rect::new(100, 600, 600, 440)).y, 548);
        let whole = place(Rect::new(0, 0, 1920, 1080));
        assert_eq!((whole.x, whole.bottom()), (780, 1032));
        assert_eq!(place(Rect::new(1900, 10, 20, 20)).right(), 1920);
    }

    #[test]
    fn the_frame_surrounds_without_touching_the_area() {
        let screen = Rect::new(0, 0, 1920, 1080);
        let area = Rect::new(100, 100, 200, 100);
        let strips = frame_strips(area, 1.0, screen);
        assert_eq!(strips.len(), 4);
        assert!(strips.iter().all(|s| s.intersect(&area).is_none()));
        assert!(frame_strips(screen, 1.5, screen).is_empty());
    }
}
