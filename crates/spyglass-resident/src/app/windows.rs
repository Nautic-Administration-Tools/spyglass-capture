//! Creates windows when they are needed and drops them with their memory afterwards.
use super::{way_out::WayOut, App, PanelWindow};
use crate::{
    audio_view::clear_of,
    blit::Sprite,
    countdown::Countdown,
    overlay::Overlay,
    panel,
    pins::Pin,
    recording_view::{RecordingView, Shown},
    screen::{attributes, floating, Screen},
    text::Fonts,
    widgets::Attention,
};
use anyhow::Result;
use spyglass_core::{log, Rect};
use spyglass_platform::Monitor;
use spyglass_ui_model::{
    backend::NativeWindows,
    fade::Fade,
    flow::panel_state::PanelAction,
    flow::{work::sentence, Effect, Event, Frozen, Phase},
    selection::{Mode, Outcome},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{event_loop::ActiveEventLoop, window::Window};

const NOT_SHOWN: &str = "The screen could not be shown";

impl App {
    pub(super) fn show(&mut self, event_loop: &ActiveEventLoop, effect: Effect) {
        match effect {
            Effect::ShowOverlay { frozen, mode } => self.open_overlay(event_loop, frozen, mode),
            Effect::SwitchMode(mode) => {
                if let Some(overlay) = &mut self.overlay {
                    let outcome = overlay.set_mode(mode);
                    self.outcome(event_loop, outcome);
                }
            }
            Effect::HideOverlay => {
                // Dropping the windows also frees their buffers, the picture and the fonts.
                self.screens.clear();
                self.overlay = None;
                self.way_out = None;
            }
            Effect::ShowPin(capture) => {
                // The monitor of an older capture may be gone.
                let made = self
                    .monitor_of(capture.area)
                    .or_else(|| self.main_monitor())
                    .ok_or_else(|| anyhow::anyhow!("no screen"));
                let made = made.and_then(|m| {
                    Pin::new(
                        event_loop,
                        &self.proxy,
                        &capture,
                        &m,
                        self.pins.len(),
                        self.palette(),
                    )
                });
                match made {
                    Ok(mut pin) => {
                        if self.rehearsal.is_none() {
                            reveal(self.native.as_deref(), &mut pin.screen, true);
                        }
                        self.pins.push(pin);
                    }
                    Err(e) => {
                        let why = format!("{}.", sentence(e));
                        self.session
                            .flow
                            .notice("The capture could not be pinned", why);
                    }
                }
            }
            Effect::StartCountdown => self.start_countdown(event_loop),
            Effect::StopCountdown => self.countdown = None,
            // The runner keeps all other effects for itself.
            _ => {}
        }
    }

    fn start_countdown(&mut self, event_loop: &ActiveEventLoop) {
        // The recorder failed at once, and the countdown is over before it began.
        if self.session.flow.is_idle() {
            return;
        }
        let video = matches!(self.session.flow.phase, Phase::CountingVideo(_));
        let seconds = match video {
            true => self.session.flow.video.countdown,
            false => self.settings().advanced.delay_seconds.clamp(1, 60),
        };
        let made = self
            .main_monitor()
            .ok_or_else(|| anyhow::anyhow!("No screen was found"))
            .and_then(|monitor| {
                let native = self.native.as_ref();
                let work = native.and_then(|n| n.work_area(&monitor).ok());
                let (proxy, total) = (&self.proxy, seconds.into());
                Countdown::new(
                    event_loop,
                    proxy,
                    &monitor,
                    work,
                    total,
                    video,
                    self.palette(),
                )
            });
        match made {
            Ok(mut countdown) => {
                let native = self.native.as_deref();
                // The recording begins the moment this window goes, which the screen may still
                // show then. So it is never in a picture.
                if let (true, Some(native), Some(handle)) =
                    (video, native, countdown.screen.handle())
                {
                    if let Err(e) = native.exclude_from_capture(handle) {
                        log::failed("Leaving the countdown out of the video", format!("{e:#}"));
                    }
                }
                match self.rehearsal {
                    Some(r) if r.shows => appear(native, &mut countdown.screen, false),
                    Some(_) => {}
                    None => {
                        appear(native, &mut countdown.screen, false);
                        reveal(native, &mut countdown.screen, false);
                    }
                }
                self.log_step("countdown visible");
                self.countdown = Some(countdown);
            }
            Err(e) => {
                // Without a visible countdown the user could not cancel, so nothing starts.
                self.session.handle(Event::Cancelled);
                let why = format!("{}. Try again.", sentence(e));
                self.session
                    .flow
                    .notice("The countdown could not start", why);
            }
        }
    }

    /// Runs the countdown. Returns when it must run again.
    pub(super) fn count_down(&mut self, event_loop: &ActiveEventLoop) -> Option<Duration> {
        let next = self.countdown.as_mut()?.tick(Instant::now());
        if next.is_none() {
            self.log_step("countdown finished");
            let tasks = self.session.handle(Event::CountedDown);
            self.perform(event_loop, tasks);
        }
        next
    }

    /// Makes the hidden overlay windows and reads the fonts while the screen is being copied.
    pub(super) fn prepare_overlay(&mut self, event_loop: &ActiveEventLoop) {
        let Ok(monitors) = self.capture.monitors() else {
            return;
        };
        for pin in &self.pins {
            pin.follow_monitors(&monitors);
        }
        let areas: Vec<Rect> = monitors.iter().map(|m| m.area).collect();
        if let Ok(screens) = self.overlay_screens(event_loop, &areas) {
            self.next_screens = (areas, screens);
        }
        self.log_step("windows made");
        self.next_fonts = Some(Fonts::default());
        self.log_step("fonts read");
        for screen in &mut self.next_screens.1 {
            screen.prepare();
        }
        self.log_step("buffers ready");
    }

    fn overlay_screens(&self, event_loop: &ActiveEventLoop, areas: &[Rect]) -> Result<Vec<Screen>> {
        let make = |area: &Rect| {
            let look = attributes("Spyglass overlay", *area);
            Screen::new(event_loop, look, &self.proxy, *area)
        };
        areas.iter().map(make).collect()
    }

    fn open_overlay(&mut self, event_loop: &ActiveEventLoop, frozen: Arc<Frozen>, mode: Mode) {
        // Until the end of this function.
        let _hurry = self.hurry.take();
        self.log_step("screen copied");
        let monitors = frozen.monitors.clone();
        let mut overlay = Overlay::new(
            frozen,
            mode,
            self.session.available,
            self.palette(),
            self.next_fonts.take().unwrap_or_default(),
        );
        // The full screen of the only monitor needs no window.
        let outcome = overlay.set_mode(mode);
        if outcome != Outcome::Continue {
            return self.outcome(event_loop, outcome);
        }
        let areas: Vec<Rect> = monitors.iter().map(|m| m.area).collect();
        let made = match std::mem::take(&mut self.next_screens) {
            (prepared, screens) if prepared == areas => Ok(screens),
            // A monitor came, went or changed since the key was pressed.
            _ => self.overlay_screens(event_loop, &areas),
        };
        match made {
            Ok(screens) => self.screens = screens,
            Err(e) => {
                let why = format!("{}. Press the capture key to try again.", sentence(e));
                return self.give_up(event_loop, NOT_SHOWN, &why);
            }
        }
        overlay.set_palette(self.palette());
        self.overlay = Some(overlay);
        self.way_out = Some(WayOut::new(Instant::now()));
        self.log_step("overlay laid out");
        // All pictures are ready before the first window appears.
        if !self.paint_overlay(event_loop, true) {
            return;
        }
        if self.rehearsal.is_some_and(|r| !r.shows) {
            return;
        }
        self.log_step("overlay painted");
        let native = self.native.clone();
        let native = native.as_deref();
        for screen in &mut self.screens {
            appear(native, screen, true);
        }
        self.settle_overlay(event_loop);
        self.log_step("overlay visible");
        if self.rehearsal.is_some() {
            return;
        }
        for screen in &mut self.screens {
            reveal(native, screen, true);
        }
        self.settle_overlay(event_loop);
        let main = self.overlay.as_ref().map_or(0, Overlay::bar_monitor);
        if let Some(screen) = self.screens.get(main) {
            screen.window.focus_window();
        }
    }

    /// A window can learn the scale of its monitor only when it appears, and then it is resized.
    fn settle_overlay(&mut self, event_loop: &ActiveEventLoop) {
        let mut changed = false;
        for screen in &self.screens {
            changed |= screen.settle();
        }
        if changed {
            log::note("The overlay had to be placed again", &[]);
            self.paint_overlay(event_loop, true);
        }
    }

    /// An overlay that cannot be painted would be a black or misleading screen, so it closes. The
    /// user hears why. False when that happened.
    pub(super) fn paint_overlay(&mut self, event_loop: &ActiveEventLoop, everything: bool) -> bool {
        let painted = self.try_to_paint(everything);
        if let Err(e) = &painted {
            self.cannot_paint(event_loop, e);
        }
        painted.is_ok()
    }

    pub(super) fn cannot_paint(&mut self, event_loop: &ActiveEventLoop, error: &anyhow::Error) {
        eprintln!("The overlay could not be painted: {error:#}");
        log::failed("Painting the overlay", format!("{error:#}"));
        self.give_up(
            event_loop,
            NOT_SHOWN,
            "Nothing was captured. Press the capture key to try again.",
        );
    }

    fn try_to_paint(&mut self, everything: bool) -> Result<()> {
        let Some(overlay) = &mut self.overlay else {
            return Ok(());
        };
        let cursor = overlay.cursor();
        for (i, screen) in self.screens.iter_mut().enumerate() {
            let changed = overlay.update(i);
            if everything || !changed.is_empty() {
                let parts = (!everything).then_some(changed.as_slice());
                screen.draw(parts, |target, clip| overlay.paint(i, target, clip))?;
            }
            screen.window.set_cursor(cursor);
            let scale = overlay.scale(i);
            let (controls, focus) = overlay.controls(i);
            screen.adapter.update_if_active(|| {
                crate::access::tree("Select what to capture", controls, focus, scale)
            });
        }
        Ok(())
    }

    pub(super) fn outcome(&mut self, event_loop: &ActiveEventLoop, outcome: Outcome) {
        let event = match outcome {
            Outcome::Continue => return,
            Outcome::Run(command) => {
                let mut tasks = Vec::new();
                // The browser must not open behind the overlay.
                if command == spyglass_ui_model::commands::CommandId::OpenHelp {
                    tasks = self.session.handle(Event::Cancelled);
                }
                tasks.extend(self.session.run(command));
                return self.perform(event_loop, tasks);
            }
            Outcome::Cancelled => Event::Cancelled,
            Outcome::Finished(choice) => Event::Chosen(choice),
        };
        let tasks = self.session.handle(event);
        self.perform(event_loop, tasks);
    }

    /// Shows the bar and the frame while a recording runs, and removes them after it.
    pub(super) fn update_recording(&mut self, event_loop: &ActiveEventLoop) {
        let Some(recording) = self.session.flow.recording() else {
            // The panel of the video can come now.
            self.panel_is_stale |= self.recording.take().is_some();
            return;
        };
        let (area, shown) = (recording.area, Shown::from(recording));
        if let Some(view) = &mut self.recording {
            view.update(shown);
            return;
        }
        let Some(monitor) = self.monitor_of(area).or_else(|| self.main_monitor()) else {
            return;
        };
        let native = self.native.clone();
        let made = RecordingView::new(
            event_loop,
            &self.proxy,
            native.as_deref(),
            &monitor,
            area,
            shown,
            self.palette(),
        );
        match made {
            Ok(mut view) => {
                let bars: Vec<Rect> = self.audio_bar.iter().map(|b| b.place).collect();
                view.keep_clear(&bars);
                if self.rehearsal.is_none() {
                    // Left out of the video before it can be seen.
                    reveal_hidden(native.as_deref(), &mut view.screen);
                }
                self.recording = Some(view);
            }
            // The key and the tray still stop it.
            Err(e) => log::failed("Showing the recording bar", format!("{e:#}")),
        }
    }

    /// Brings the panel window in step with the flow.
    pub(super) fn update_panel(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let flow = &self.session.flow;
        let wanted = flow.panel_visible && flow.is_idle();
        let (Some(state), true) = (&flow.panel, wanted) else {
            self.panel = None;
            return Ok(());
        };
        let shows = flow.panel_shows;
        let closes_after = state.closes_after;
        let area = state.capture().map(|c| c.area);
        let palette = self.palette();
        let available = self.session.available;
        let monitor = match area
            .and_then(|a| self.monitor_of(a))
            .or_else(|| self.main_monitor())
        {
            Some(monitor) => monitor,
            None => anyhow::bail!("No screen was found"),
        };
        let work = self
            .native
            .as_ref()
            .and_then(|n| n.work_area(&monitor).ok());
        let now = self.now();

        let (fonts, attention) = match &mut self.panel {
            Some(panel) => (panel.fonts.take(), panel.attention),
            None => (Some(Fonts::default()), Attention::default()),
        };
        let fonts = fonts.unwrap_or_default();
        let state = self.session.flow.panel.as_ref().expect("checked above");
        let picture = panel::draw(state, available, attention, &fonts, palette, monitor.scale);
        let (width, height) = (picture.pixmap.width(), picture.pixmap.height());
        let place = panel::place(&monitor, work, width, height);
        // The bar of an audio recording is often in the same corner. The panel goes above it.
        let bars: Vec<Rect> = self.audio_bar.iter().map(|b| b.place).collect();
        let place = clear_of(place, &bars, work.unwrap_or(monitor.area), monitor.scale);

        let is_new = self.panel.is_none();
        if is_new {
            // `with_active(false)`: the panel appears without taking the keyboard.
            let look = floating(attributes("Spyglass panel", place)).with_active(false);
            let screen = Screen::new(event_loop, look, &self.proxy, place)?;
            self.panel = Some(PanelWindow {
                screen,
                controls: Vec::new(),
                attention,
                // Set below, as for every new content.
                fade: Fade::new(now, Duration::ZERO),
                shows: shows.wrapping_sub(1),
                scale: monitor.scale,
                hovered: false,
                pressed: None,
                pointer: (0.0, 0.0),
                fonts: None,
            });
        }
        let rehearsal = self.rehearsal.is_some();
        let Some(panel) = &mut self.panel else {
            return Ok(());
        };
        let visible = closes_after.unwrap_or_else(|| {
            Duration::from_secs(u64::from(self.session.settings.advanced.panel_seconds))
        });
        panel.fonts = Some(fonts);
        panel.controls = picture.controls;
        panel.scale = monitor.scale;
        panel.screen.place(place);
        let sprite = Sprite {
            x: 0,
            y: 0,
            pixmap: picture.pixmap,
        };
        panel.screen.draw(None, |target, clip| {
            // A window that did not follow the new size yet still gets a clean edge.
            target.fill(target.bounds(), clip, palette.window, 255);
            target.sprite(&sprite, clip);
        })?;
        if panel.shows != shows {
            panel.shows = shows;
            panel.fade = Fade::new(now, visible);
        }
        let (controls, focus, scale) = (&panel.controls, panel.attention.focus, panel.scale);
        panel
            .screen
            .adapter
            .update_if_active(|| crate::access::tree("Capture finished", controls, focus, scale));
        if is_new && !rehearsal {
            reveal(self.native.as_deref(), &mut panel.screen, false);
            // Drawn again in the next round when the window had to change.
            self.panel_is_stale |= panel.screen.settle();
        }
        Ok(())
    }

    /// Runs the timer of the panel. Returns when it must run again.
    pub(super) fn fade_panel(&mut self) -> Option<Duration> {
        let now = self.now();
        let stays = self.session.flow.panel.as_ref().is_some_and(|p| p.stays());
        let panel = self.panel.as_mut()?;
        let hold = stays || panel.hovered;
        let opacity = panel.fade.opacity(now, hold);
        let native = self.native.as_ref().zip(panel.screen.handle());
        match (opacity, native) {
            (Some(opacity), Some((native, handle))) => {
                let _ = native.set_opacity(handle, opacity);
            }
            (Some(opacity), None) if opacity >= 1.0 => {}
            // Without help from the system a window cannot fade, so it closes at once.
            _ => {
                // As if closed by the user, so a notice does not come back.
                self.session.panel_action(PanelAction::Close);
                self.panel = None;
                // The end of an audio recording may have waited for this panel to go.
                self.panel_is_stale |= self.session.flow.panel_visible;
                return self.panel_is_stale.then_some(Duration::ZERO);
            }
        }
        (!hold).then(|| panel.fade.next_change(now))
    }

    pub(super) fn main_monitor(&self) -> Option<Monitor> {
        let monitors = self.capture.monitors().ok()?;
        monitors
            .iter()
            .find(|m| m.primary)
            .or(monitors.first())
            .cloned()
    }

    /// The monitor with the largest part of `area`.
    pub(super) fn monitor_of(&self, area: Rect) -> Option<Monitor> {
        let part = |m: &Monitor| {
            m.area
                .intersect(&area)
                .map_or(0, |r| u64::from(r.width) * u64::from(r.height))
        };
        let monitors = self.capture.monitors().ok()?;
        monitors
            .iter()
            .max_by_key(|m| part(m))
            .filter(|m| part(m) > 0)
            .cloned()
    }

    /// Any window of ours, also one that is still being prepared.
    pub(super) fn screen(&self, id: winit::window::WindowId) -> Option<&Screen> {
        let panel = self.panel.iter().map(|p| &p.screen);
        let countdown = self.countdown.iter().map(|c| &c.screen);
        let pins = self.pins.iter().map(|p| &p.screen);
        let recording = self.recording.iter().map(|r| &r.screen);
        let audio = self.audio_bar.iter().map(|b| &b.screen);
        let setup = self.video_setup.iter().map(|v| &v.screen);
        (self.screens.iter().chain(&self.next_screens.1))
            .chain(
                panel
                    .chain(countdown)
                    .chain(recording)
                    .chain(audio)
                    .chain(setup)
                    .chain(pins),
            )
            .find(|s| s.window.id() == id)
    }

    pub(super) fn window(&self, id: winit::window::WindowId) -> Option<Place> {
        let same = |w: &Window| w.id() == id;
        if let Some(i) = self.screens.iter().position(|s| same(&s.window)) {
            return Some(Place::Overlay(i));
        }
        if self.panel.as_ref().is_some_and(|p| same(&p.screen.window)) {
            return Some(Place::Panel);
        }
        let countdown = self.countdown.as_ref();
        if countdown.is_some_and(|c| same(&c.screen.window)) {
            return Some(Place::Countdown);
        }
        if self
            .recording
            .as_ref()
            .is_some_and(|r| same(&r.screen.window))
        {
            return Some(Place::Recording);
        }
        if self
            .audio_bar
            .as_ref()
            .is_some_and(|b| same(&b.screen.window))
        {
            return Some(Place::Audio);
        }
        let setup = self.video_setup.as_ref();
        if setup.is_some_and(|v| same(&v.screen.window)) {
            return Some(Place::VideoSetup);
        }
        self.pins
            .iter()
            .position(|p| same(&p.screen.window))
            .map(Place::Pin)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Place {
    Overlay(usize),
    Panel,
    Countdown,
    Recording,
    Audio,
    VideoSetup,
    Pin(usize),
}

/// Makes it a tool window: not in the taskbar and not in Alt+Tab.
fn dress(native: Option<&dyn NativeWindows>, screen: &Screen, takes_focus: bool) {
    if let (Some(native), Some(handle)) = (native, screen.handle()) {
        let dressed = native.make_tool_window(handle, takes_focus);
        // Only the panel fades. Being ready for it from the start keeps its picture.
        let ready = if takes_focus {
            Ok(())
        } else {
            native.set_opacity(handle, 1.0)
        };
        if let Err(e) = dressed.and(ready) {
            eprintln!("A window keeps its normal style: {e:#}");
        }
    }
}

/// Shows the finished picture as soon as possible. The toolkit does not know it yet.
fn appear(native: Option<&dyn NativeWindows>, screen: &mut Screen, takes_focus: bool) {
    dress(native, screen, takes_focus);
    if let (Some(native), Some(handle)) = (native, screen.handle()) {
        if native.show(handle).is_ok() {
            screen.present();
        }
    }
}

/// Shows a window that stays out of screen captures, without giving it the keyboard.
pub(super) fn reveal_hidden(native: Option<&dyn NativeWindows>, screen: &mut Screen) {
    dress(native, screen, false);
    if let (Some(native), Some(handle)) = (native, screen.handle()) {
        if let Err(e) = native.exclude_from_capture(handle) {
            log::failed("Leaving the bar out of the video", format!("{e:#}"));
        }
    }
    reveal(native, screen, false);
}

/// Shows the window before a video: with the keyboard, and left out of screen captures.
pub(super) fn reveal_focused(native: Option<&dyn NativeWindows>, screen: &mut Screen) {
    dress(native, screen, true);
    if let (Some(native), Some(handle)) = (native, screen.handle()) {
        if let Err(e) = native.exclude_from_capture(handle) {
            log::failed("Leaving the video window out of captures", format!("{e:#}"));
        }
    }
    reveal(native, screen, true);
    screen.window.focus_window();
}

/// Tells the toolkit that a window is visible, which also gives it the keyboard when wanted. After
/// `appear` nothing changes on the screen; without it this is what shows the window.
fn reveal(native: Option<&dyn NativeWindows>, screen: &mut Screen, takes_focus: bool) {
    dress(native, screen, takes_focus);
    screen.show();
    // The toolkit put its own styles back while showing.
    dress(native, screen, takes_focus);
    screen.present();
}
