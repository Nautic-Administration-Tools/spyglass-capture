//! The small bar during an audio recording: time, one level meter for each source, and the
//! buttons. The user can drag it. It never takes the keyboard and is left out of captures.
use crate::{
    app::UserEvent,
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
    audio::AudioRecording, backend::NativeWindows, flow::BarAction, icons::Icon, palette::Palette,
};
use tiny_skia::Pixmap;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
};

pub const WIDTH: f32 = 420.0;
pub const HEIGHT: f32 = 44.0;
const WINDOW: &str = "Spyglass audio recording";
const METERS: usize = 4;
const STEPS: f32 = 8.0;
const LINE: f32 = 17.0;
const GAP: f32 = 6.0;
/// Between the bar and the edges of the screen, in points.
const AWAY: f32 = 12.0;

/// What the bar shows. It is painted again only when this changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub started: bool,
    pub paused: bool,
    pub asking: bool,
    pub stopping: bool,
    pub seconds: u64,
    /// Heights of the level meters, 0 to 8, one for each source. With more sources than meters
    /// the last one shows the loudest of the rest.
    pub meters: Vec<u8>,
    pub notice: Option<String>,
}

/// Quiet speech still moves the meter.
fn step(level: u8) -> u8 {
    ((f32::from(level.min(100)) / 100.0).sqrt() * STEPS).round() as u8
}

impl From<&AudioRecording> for Shown {
    fn from(r: &AudioRecording) -> Self {
        let now = &r.now;
        let count = now.sources.len().max(now.levels.len());
        let level = |i: usize| now.levels.get(i).copied().unwrap_or(0);
        let meters = (0..count.min(METERS)).map(|i| match (i + 1 == METERS, count > METERS) {
            (true, true) => (i..count).map(level).max().unwrap_or(0),
            _ => level(i),
        });
        Self {
            started: now.started,
            paused: now.paused,
            asking: r.asking_discard,
            stopping: now.stopping,
            seconds: now.ms / 1000,
            meters: meters.map(step).collect(),
            notice: now.notice.clone(),
        }
    }
}

fn buttons(shown: &Shown) -> Vec<(Icon, &'static str, &'static str, BarAction, Look)> {
    use BarAction::*;
    use Look::{Main, Outlined};
    if shown.stopping {
        return Vec::new();
    }
    if shown.asking {
        let yes = "Yes, discard the audio";
        return vec![
            (Icon::Delete, "Discard", yes, ReallyDiscard, Outlined),
            (Icon::Check, "Keep", "Keep recording", KeepRecording, Main),
        ];
    }
    let (pause, stop) = ("Pause the audio recording", "Stop and save the audio");
    let pause = match shown.paused {
        true => (
            Icon::Play,
            "Resume",
            "Resume the audio recording",
            Resume,
            Outlined,
        ),
        false => (Icon::PauseRecording, "Pause", pause, Pause, Outlined),
    };
    vec![
        pause,
        (Icon::StopRecording, "Stop", stop, Stop, Main),
        (
            Icon::Delete,
            "Discard",
            "Discard the audio",
            Discard,
            Outlined,
        ),
    ]
}

fn words(shown: &Shown) -> String {
    if shown.asking {
        "Discard this audio?".to_owned()
    } else if shown.stopping {
        "Saving the audio…".to_owned()
    } else if !shown.started {
        "Starting…".to_owned()
    } else {
        length_text(shown.seconds * 1000)
    }
}

/// What a screen reader says about the whole bar.
fn summary(shown: &Shown) -> String {
    let what = match () {
        _ if shown.asking => "Discard this audio?",
        _ if shown.stopping => "Saving the audio",
        _ if !shown.started => "Audio recording is starting",
        _ if shown.paused => "Audio recording paused",
        _ => "Recording audio",
    };
    let length = length_text(shown.seconds * 1000);
    match &shown.notice {
        Some(notice) => format!("{what}, {length}. {notice}"),
        None => format!("{what}, {length}"),
    }
}

pub fn draw(
    shown: &Shown,
    hover: Option<usize>,
    fonts: &Fonts,
    p: &Palette,
    scale: f32,
) -> (Pixmap, Vec<Control<BarAction>>) {
    let notice = shown.notice.as_deref().map_or_else(Vec::new, |text| {
        let limit = (WIDTH - 28.0) * scale;
        fonts.wrap(text, 12.0 * scale, Weight::Regular, limit, 2)
    });
    let extra = match notice.len() {
        0 => 0.0,
        lines => LINE * lines as f32 + 6.0,
    };
    let height = HEIGHT + extra;
    let mut c = Canvas::new(WIDTH, height, scale, fonts);
    let whole = Area::new(0.0, 0.0, WIDTH, height);
    c.fill(whole, 0.0, p.window);
    c.outline(whole, 8.0, 1.0, p.border);
    let middle = HEIGHT / 2.0;
    c.icon(
        Area::new(12.0, middle - 8.0, 16.0, 16.0),
        Icon::RecordAudio,
        p,
    );
    let dot = if shown.paused { p.muted } else { p.bad };
    c.fill(Area::new(36.0, middle - 5.0, 10.0, 10.0), 5.0, dot);
    let words = words(shown);
    c.text(&words, 54.0, middle, 14.0, Weight::Semibold, p.text);
    if shown.started && !shown.asking && !shown.stopping {
        for (i, level) in shown.meters.iter().enumerate() {
            let x = 120.0 + 8.0 * i as f32;
            c.fill(Area::new(x, middle - 11.0, 5.0, 22.0), 2.0, p.hover);
            let high = 22.0 * f32::from(*level) / STEPS;
            if high > 0.0 {
                let color = if shown.paused { p.muted } else { p.good };
                c.fill(Area::new(x, middle + 11.0 - high, 5.0, high), 2.0, color);
            }
        }
    }
    let mut y = HEIGHT + LINE / 2.0 - 2.0;
    for line in &notice {
        c.text(line, 14.0, y, 12.0, Weight::Regular, p.text);
        y += LINE;
    }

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

/// The lower right corner of the part of a screen that the taskbar leaves free.
pub fn corner(free: Rect, scale: f32, width: u32, height: u32) -> Rect {
    let away = (AWAY * scale).round() as i32;
    let x = free.right() - width as i32 - away;
    let y = free.bottom() - height as i32 - away;
    Rect::new(x, y, width, height)
}

/// Moves `place` up until it covers none of the `others`. It stays where it is when there is no
/// room above.
pub fn clear_of(place: Rect, others: &[Rect], free: Rect, scale: f32) -> Rect {
    let away = (AWAY / 2.0 * scale).round() as i32;
    let mut moved = place;
    // Each turn goes above one of them.
    for _ in 0..=others.len() {
        let Some(other) = others.iter().find(|o| o.intersect(&moved).is_some()) else {
            return if moved.y >= free.y { moved } else { place };
        };
        moved.y = other.y - away - moved.height as i32;
    }
    place
}

pub struct AudioView {
    pub screen: Screen,
    controls: Vec<Control<BarAction>>,
    fonts: Fonts,
    scale: f32,
    palette: &'static Palette,
    shown: Shown,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// Where the pointer holds the bar, in pixels of the window.
    held: Option<PhysicalPosition<f64>>,
    pointer: PhysicalPosition<f64>,
    pub place: Rect,
}

impl AudioView {
    pub fn new(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        native: Option<&dyn NativeWindows>,
        monitor: &Monitor,
        others: &[Rect],
        shown: Shown,
        palette: &'static Palette,
    ) -> Result<Self> {
        let fonts = Fonts::default();
        let (pixmap, controls) = draw(&shown, None, &fonts, palette, monitor.scale);
        let free = native
            .and_then(|n| n.work_area(monitor).ok())
            .unwrap_or(monitor.area);
        let place = corner(free, monitor.scale, pixmap.width(), pixmap.height());
        let place = clear_of(place, others, free, monitor.scale);
        let look = floating(attributes(WINDOW, place)).with_active(false);
        let screen = Screen::new(event_loop, look, proxy, place)?;
        let mut this = Self {
            screen,
            controls,
            fonts,
            scale: monitor.scale,
            palette,
            shown,
            hover: None,
            pressed: None,
            held: None,
            pointer: Default::default(),
            place,
        };
        this.show(pixmap);
        Ok(this)
    }

    fn show(&mut self, pixmap: Pixmap) {
        // A notice makes the bar higher. Its lower edge stays.
        if (pixmap.width(), pixmap.height()) != (self.place.width, self.place.height) {
            let bottom = self.place.bottom();
            self.place = Rect::new(
                self.place.x,
                bottom - pixmap.height() as i32,
                pixmap.width(),
                pixmap.height(),
            );
            self.screen.place(self.place);
        }
        let (sprite, window) = (Sprite { x: 0, y: 0, pixmap }, self.palette.window);
        let painted = self.screen.draw(None, |target, clip| {
            target.fill(target.bounds(), clip, window, 255);
            target.sprite(&sprite, clip);
        });
        if let Err(e) = painted {
            eprintln!("The audio bar could not be painted: {e:#}");
        }
        self.describe();
    }

    pub fn describe(&mut self) {
        let (controls, scale) = (&self.controls, self.scale);
        let title = summary(&self.shown);
        self.screen
            .adapter
            .update_if_active(|| crate::access::tree(&title, controls, None, scale));
    }

    fn paint(&mut self) {
        let (pixmap, controls) = draw(
            &self.shown,
            self.hover,
            &self.fonts,
            self.palette,
            self.scale,
        );
        self.controls = controls;
        self.show(pixmap);
    }

    /// Draws again when something changed. Returns whether the clock moved.
    pub fn update(&mut self, shown: Shown) -> bool {
        if shown == self.shown {
            return false;
        }
        let buttons = |s: &Shown| (s.asking, s.stopping, s.paused);
        // Other buttons: what was under the pointer may be something else now.
        if buttons(&shown) != buttons(&self.shown) {
            self.pressed = None;
        }
        let ticked = shown.seconds != self.shown.seconds;
        self.shown = shown;
        self.paint();
        ticked
    }

    /// Back to the corner of a screen, when the one it was on is gone.
    pub fn move_to(&mut self, monitor: &Monitor, free: Rect) {
        self.scale = monitor.scale;
        let (pixmap, controls) = draw(&self.shown, None, &self.fonts, self.palette, monitor.scale);
        self.controls = controls;
        self.place = corner(free, monitor.scale, pixmap.width(), pixmap.height());
        self.screen.place(self.place);
        self.show(pixmap);
    }

    pub fn pressed_by_reader(&self, control: usize) -> Option<BarAction> {
        self.controls.get(control).map(|c| c.action)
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
                self.pointer = *position;
                match self.held {
                    // The window follows, so the pointer stays on the same spot of it.
                    Some(held) => {
                        self.place.x += (position.x - held.x).round() as i32;
                        self.place.y += (position.y - held.y).round() as i32;
                        self.screen.place(self.place);
                    }
                    None => {
                        let scale = f64::from(self.scale);
                        let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                        self.hover = at(&self.controls, x, y);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    self.pressed = self.hover;
                    self.held = self.hover.is_none().then_some(self.pointer);
                }
                ElementState::Released => {
                    self.held = None;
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
    use spyglass_core::audio::AudioSource;
    use spyglass_ui_model::palette::{DARK, LIGHT};

    #[test]
    fn every_state_of_the_bar_fits() {
        let fonts = Fonts::default();
        let long = Shown {
            started: true,
            paused: true,
            seconds: 36_000,
            meters: vec![8; 4],
            ..Shown::default()
        };
        let asking = Shown {
            asking: true,
            ..long.clone()
        };
        let waiting = Shown {
            notice: Some("Teams is not running yet. It is recorded as soon as it starts".into()),
            ..long.clone()
        };
        for (shown, buttons) in [(long, 3), (asking, 2), (Shown::default(), 3), (waiting, 3)] {
            for (p, scale) in [(&LIGHT, 1.0), (&DARK, 2.0)] {
                let (pixmap, controls) = draw(&shown, None, &fonts, p, scale);
                assert_eq!(pixmap.width(), (WIDTH * scale) as u32);
                assert_eq!(controls.len(), buttons);
                let text = fonts.width(&words(&shown), 14.0 * scale, Weight::Semibold) / scale;
                assert!(54.0 + text < controls[0].area.x, "{shown:?}");
                let meters = 120.0 + 8.0 * METERS as f32;
                assert!(shown.asking || meters < controls[0].area.x, "{shown:?}");
                assert_eq!(
                    shown.notice.is_some(),
                    pixmap.height() as f32 > HEIGHT * scale
                );
            }
        }
    }

    #[test]
    fn many_sources_share_the_last_meter() {
        let mut r = AudioRecording::new(vec![AudioSource::DefaultMicrophone; 6]);
        r.now.levels = vec![100, 0, 25, 4, 100, 0];
        assert_eq!(Shown::from(&r).meters, [8, 0, 4, 8]);
        r.now.sources.truncate(2);
        r.now.levels.truncate(2);
        assert_eq!(Shown::from(&r).meters, [8, 0]);
    }

    #[test]
    fn it_starts_in_the_corner_and_covers_no_other_window() {
        let free = Rect::new(0, 0, 1920, 1040);
        let place = corner(free, 1.0, 420, 44);
        assert_eq!((place.right(), place.bottom()), (1908, 1028));
        let panel = Rect::new(1532, 900, 376, 128);
        let video = Rect::new(1500, 800, 360, 90);
        let clear = clear_of(place, &[panel, video], free, 1.0);
        assert!(clear.intersect(&panel).is_none() && clear.intersect(&video).is_none());
        assert_eq!(clear.x, place.x);
        assert_eq!(clear_of(place, &[free], free, 1.0), place, "no room");
    }
}
