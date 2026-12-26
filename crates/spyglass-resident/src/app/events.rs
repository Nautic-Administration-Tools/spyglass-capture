//! Turns window events into input for the overlay, the panel and the pins.
use super::{trouble::studio_message, way_out, windows::Place, App, UserEvent, BETWEEN_CAPTURES};
use crate::{access, widgets};
use spyglass_core::log;
use spyglass_ui_model::{
    flow::{BarAction, Event, Phase},
    selection::{Choice, Mode, Source},
};
use std::time::Instant;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    keyboard::{Key, NamedKey},
    window::WindowId,
};

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.guarded(event_loop, |app| app.begin(event_loop));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.guarded(event_loop, |app| app.on_user_event(event_loop, event));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.guarded(event_loop, |app| app.on_window_event(event_loop, id, event));
    }

    /// Runs when all waiting events are handled, so many mouse moves give one picture.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.guarded(event_loop, |app| app.on_wait(event_loop));
    }
}

impl App {
    fn on_user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let tasks = match event {
            UserEvent::Wake => {
                let before = self.session.changes;
                let tasks = self.session.news();
                // The sound levels wake often. Only the bar follows them.
                if tasks.is_empty() && before == self.session.changes {
                    return;
                }
                tasks
            }
            UserEvent::Command(command) => self.session.run(command),
            UserEvent::NearTray => {
                self.session.look_at_sign_in();
                return;
            }
            UserEvent::StartWithSystem => {
                let tasks = self.session.toggle_start_with_system();
                if let Some(tray) = &mut self.tray {
                    tray.forget();
                }
                tasks
            }
            UserEvent::Question(question, reply) => {
                let (status, tasks) = self.session.answer(question);
                let _ = reply.try_send(status);
                tasks
            }
            UserEvent::Assistant(event) => return self.assist(event_loop, event),
            UserEvent::Access(event) => return self.access(event_loop, event),
            UserEvent::StudioFailed(lived) => {
                let (title, body) = studio_message(lived);
                self.session.flow.notice(title, body.into());
                Vec::new()
            }
        };
        self.perform(event_loop, tasks);
    }

    fn on_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        mut event: WindowEvent,
    ) {
        if let WindowEvent::ScaleFactorChanged {
            inner_size_writer, ..
        } = &mut event
        {
            if let Some(screen) = self.screen(id) {
                screen.keep_size(inner_size_writer);
            }
            // The panel is drawn again for the new scale.
            self.panel_is_stale |= matches!(self.window(id), Some(Place::Panel));
        }
        if let WindowEvent::ModifiersChanged(modifiers) = &event {
            self.modifiers = modifiers.state();
        }
        let place = self.window(id);
        if let (
            WindowEvent::Touch(touch),
            Some(
                Place::Overlay(_)
                | Place::Panel
                | Place::Countdown
                | Place::Recording
                | Place::Audio
                | Place::VideoSetup,
            ),
        ) = (&event, place)
        {
            for event in way_out::as_mouse(touch) {
                self.on_window_event(event_loop, id, event);
            }
            return;
        }
        match place {
            Some(Place::Overlay(i)) => self.overlay_event(event_loop, i, event),
            Some(Place::Panel) => self.panel_event(event_loop, event),
            Some(Place::Pin(i)) if self.pins[i].event(&event) => {
                self.pins.remove(i);
            }
            Some(Place::Countdown) => {
                if self.countdown.as_mut().is_some_and(|c| c.event(&event)) {
                    let tasks = self.session.handle(Event::Cancelled);
                    self.perform(event_loop, tasks);
                }
            }
            Some(Place::Recording) => {
                let action = self.recording.as_mut().and_then(|r| r.event(&event));
                if let Some(action) = action {
                    self.press_bar(event_loop, action);
                }
            }
            Some(Place::Audio) => {
                let action = self.audio_bar.as_mut().and_then(|b| b.event(&event));
                if let Some(action) = action {
                    self.press_audio(event_loop, action);
                }
            }
            Some(Place::VideoSetup) => {
                let shift = self.modifiers.shift_key();
                let view = self.video_setup.as_mut();
                if let Some(action) = view.and_then(|v| v.event(&event, shift)) {
                    self.press_setup(event_loop, action);
                }
            }
            // The last case is an event of a window that is already gone.
            Some(Place::Pin(_)) | None => {}
        }
    }

    fn on_wait(&mut self, event_loop: &ActiveEventLoop) {
        let screens = self.watch_screens(event_loop);
        let way_out = self.watch_way_out(event_loop);
        self.rehearse(event_loop);
        if self.session.flow.is_idle() {
            // A capture that failed or needed no overlay leaves nothing behind.
            self.next_screens = Default::default();
            self.next_fonts = None;
            self.hurry = None;
        }
        if matches!(self.session.flow.phase, Phase::Counting) {
            self.hurry = None;
        }
        let countdown = self.count_down(event_loop);
        let (tasks, recording) = self.session.watch_recording(Instant::now());
        if !tasks.is_empty() {
            self.perform(event_loop, tasks);
        }
        let (tasks, audio) = self.session.watch_audio(Instant::now());
        if !tasks.is_empty() {
            self.perform(event_loop, tasks);
        }
        self.update_video_setup(event_loop);
        self.update_recording(event_loop);
        self.update_audio_bar(event_loop);
        self.paint_overlay(event_loop, false);
        if self.panel_is_stale {
            self.panel_is_stale = false;
            if let Err(e) = self.update_panel(event_loop) {
                eprintln!("The panel could not be shown: {e:#}");
                log::failed("Showing the panel", format!("{e:#}"));
                self.session.handle(Event::PanelClosed);
            }
        }
        self.update_tray();
        let tray = self.retry_tray();
        let pause = self.session.watch_pause(Instant::now());
        let waits = [
            self.fade_panel(),
            countdown,
            pause,
            screens,
            way_out,
            recording,
            audio,
            tray,
        ];
        let wait = waits.into_iter().flatten().min();
        let mut wait = wait.map(|wait| Instant::now() + wait);
        if let Some(r) = self.rehearsal {
            let next = match r.captures_at {
                Some(at) => self.started + at,
                None => self.started + r.ends_after,
            };
            wait = Some(wait.map_or(next, |w| w.min(next)));
        }
        event_loop.set_control_flow(wait.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

fn rehearsal_keeps(rehearsal: Option<super::Rehearsal>) -> bool {
    rehearsal.is_none_or(|r| r.keeps)
}

impl App {
    fn overlay_event(&mut self, event_loop: &ActiveEventLoop, monitor: usize, event: WindowEvent) {
        let (Some(overlay), Some(screen)) = (&mut self.overlay, self.screens.get_mut(monitor))
        else {
            return;
        };
        screen.adapter.process_event(&screen.window, &event);
        if let (WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. }, Some(way)) =
            (&event, &mut self.way_out)
        {
            way.used(Instant::now());
        }
        let modifiers = self.modifiers;
        let outcome = match event {
            WindowEvent::RedrawRequested => {
                // The buffer always holds the last picture, so nothing has to be drawn again.
                if !screen.present() {
                    let painted =
                        screen.draw(None, |target, clip| overlay.paint(monitor, target, clip));
                    if let Err(e) = painted {
                        self.cannot_paint(event_loop, &e);
                    }
                }
                return;
            }
            WindowEvent::CloseRequested => overlay.cancel(),
            WindowEvent::CursorMoved { position, .. } => {
                overlay.pointer(monitor, position.x, position.y)
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => overlay.press(state == ElementState::Pressed, modifiers),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => overlay.cancel(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => overlay.key(
                &event.logical_key,
                event.state == ElementState::Pressed,
                event.repeat,
                modifiers,
            ),
            _ => return,
        };
        self.outcome(event_loop, outcome);
    }

    fn panel_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let Some(panel) = &mut self.panel else { return };
        panel
            .screen
            .adapter
            .process_event(&panel.screen.window, &event);
        let before = (panel.attention, panel.hovered);
        let mut chosen = None;
        match event {
            WindowEvent::RedrawRequested => self.panel_is_stale = true,
            WindowEvent::CursorEntered { .. } => panel.hovered = true,
            WindowEvent::CursorLeft { .. } => {
                panel.hovered = false;
                panel.attention.hover = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                panel.hovered = true;
                let scale = f64::from(panel.scale);
                panel.pointer = ((position.x / scale) as f32, (position.y / scale) as f32);
                let (x, y) = panel.pointer;
                panel.attention.hover = widgets::at(&panel.controls, x, y);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => panel.pressed = panel.attention.hover,
                // A click counts when it starts and ends on the same control.
                ElementState::Released => {
                    let start = panel.pressed.take();
                    chosen = start.filter(|_| start == panel.attention.hover);
                }
            },
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::Tab) => {
                    let count = panel.controls.len();
                    panel.attention.step(count, self.modifiers.shift_key());
                }
                Key::Named(NamedKey::Enter | NamedKey::Space) => chosen = panel.attention.focus,
                Key::Named(NamedKey::Escape) => chosen = panel.controls.len().checked_sub(1),
                _ => {}
            },
            WindowEvent::CloseRequested => chosen = panel.controls.len().checked_sub(1),
            _ => {}
        }
        self.panel_is_stale |= before != (panel.attention, panel.hovered);
        if let Some(i) = chosen {
            self.press_panel(event_loop, i);
        }
    }

    fn press_panel(&mut self, event_loop: &ActiveEventLoop, control: usize) {
        let action = self
            .panel
            .as_ref()
            .and_then(|p| p.controls.get(control))
            .map(|c| c.action);
        if let Some(action) = action {
            let tasks = self.session.panel_action(action);
            self.panel_is_stale = true;
            self.perform(event_loop, tasks);
        }
    }

    fn press_bar(&mut self, event_loop: &ActiveEventLoop, action: BarAction) {
        let tasks = self.session.handle(Event::Bar(action));
        self.perform(event_loop, tasks);
    }

    fn press_audio(&mut self, event_loop: &ActiveEventLoop, action: BarAction) {
        let tasks = self.session.audio_bar(action);
        self.perform(event_loop, tasks);
    }

    /// Requests of screen readers.
    fn access(&mut self, event_loop: &ActiveEventLoop, event: accesskit_winit::Event) {
        use accesskit_winit::WindowEvent as Access;
        let place = self.window(event.window_id);
        match (event.window_event, place) {
            (Access::InitialTreeRequested, Some(Place::Overlay(_))) => {
                self.paint_overlay(event_loop, false);
            }
            (Access::InitialTreeRequested, Some(Place::Panel)) => self.panel_is_stale = true,
            (Access::InitialTreeRequested, Some(Place::Countdown)) => {
                if let Some(countdown) = &mut self.countdown {
                    countdown.describe();
                }
            }
            (Access::InitialTreeRequested, Some(Place::Pin(i))) => self.pins[i].describe(),
            (Access::InitialTreeRequested, Some(Place::Recording)) => {
                if let Some(view) = &mut self.recording {
                    view.describe();
                }
            }
            (Access::InitialTreeRequested, Some(Place::Audio)) => {
                if let Some(bar) = &mut self.audio_bar {
                    bar.describe();
                }
            }
            (Access::InitialTreeRequested, Some(Place::VideoSetup)) => {
                if let Some(view) = &mut self.video_setup {
                    view.describe();
                }
            }
            (Access::ActionRequested(request), Some(place)) => {
                let Some(control) = access::pressed(&request) else {
                    return;
                };
                match place {
                    Place::Overlay(_) => {
                        let Some(overlay) = &mut self.overlay else {
                            return;
                        };
                        let outcome = overlay.activate(control);
                        self.outcome(event_loop, outcome);
                    }
                    Place::Panel => self.press_panel(event_loop, control),
                    Place::Countdown => {
                        let tasks = self.session.handle(Event::Cancelled);
                        self.perform(event_loop, tasks);
                    }
                    Place::Pin(i) => drop(self.pins.remove(i)),
                    Place::VideoSetup => {
                        let view = self.video_setup.as_ref();
                        if let Some(action) = view.and_then(|v| v.pressed_by_reader(control)) {
                            self.press_setup(event_loop, action);
                        }
                    }
                    Place::Audio => {
                        let bar = self.audio_bar.as_ref();
                        if let Some(action) = bar.and_then(|b| b.pressed_by_reader(control)) {
                            self.press_audio(event_loop, action);
                        }
                    }
                    Place::Recording => {
                        let view = self.recording.as_ref();
                        let action = view.and_then(|r| r.controls.get(control)).map(|c| c.action);
                        if let Some(action) = action {
                            self.press_bar(event_loop, action);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Automated runs: captures without visible windows, then the end.
    fn rehearse(&mut self, event_loop: &ActiveEventLoop) {
        let Some(rehearsal) = &mut self.rehearsal else {
            return;
        };
        if self.started.elapsed() >= rehearsal.ends_after {
            return event_loop.exit();
        }
        if rehearsal
            .captures_at
            .is_some_and(|at| self.started.elapsed() >= at)
        {
            rehearsal.captures_left = rehearsal.captures_left.saturating_sub(1);
            let more = rehearsal.captures_left > 0;
            rehearsal.captures_at = more.then(|| self.started.elapsed() + BETWEEN_CAPTURES);
            self.capture_started = Instant::now();
            let command = rehearsal.command;
            let tasks = self.session.run(command);
            self.perform(event_loop, tasks);
        }
        if let Some(overlay) = &self.overlay {
            self.log_step("overlay ready");
            if !rehearsal_keeps(self.rehearsal) {
                let tasks = self.session.handle(Event::Cancelled);
                return self.perform(event_loop, tasks);
            }
            let area = overlay.area(overlay.bar_monitor());
            let choice = Choice {
                window: None,
                area,
                source: Source::Region,
                mode: Mode::Region,
            };
            let tasks = self.session.handle(Event::Chosen(choice));
            self.perform(event_loop, tasks);
        }
    }
}
