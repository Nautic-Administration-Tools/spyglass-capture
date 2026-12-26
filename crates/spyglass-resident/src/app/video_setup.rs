//! The window before a video.
use super::{windows::reveal_focused, App};
use crate::video_setup::VideoSetupView;
use spyglass_core::{log, Rect};
use spyglass_ui_model::flow::{Event, SetupAction};
use winit::event_loop::ActiveEventLoop;

impl App {
    /// Shows the window while the flow asks for the choices, and removes it after that.
    pub(super) fn update_video_setup(&mut self, event_loop: &ActiveEventLoop) {
        let Some(setup) = self.session.flow.video_setup() else {
            // The panel may have waited for it to go.
            self.panel_is_stale |= self.video_setup.take().is_some();
            return;
        };
        if let Some(view) = &mut self.video_setup {
            view.update(setup);
            return;
        }
        let setup = setup.clone();
        let area = setup.target.area;
        let native = self.native.clone();
        let bars: Vec<Rect> = self.audio_bar.iter().map(|b| b.place).collect();
        let made = self
            .monitor_of(area)
            .or_else(|| self.main_monitor())
            .ok_or_else(|| anyhow::anyhow!("No screen was found"))
            .and_then(|monitor| {
                VideoSetupView::new(
                    event_loop,
                    &self.proxy,
                    native.as_deref(),
                    &monitor,
                    &bars,
                    setup,
                    self.palette(),
                )
            });
        match made {
            Ok(mut view) => {
                if self.rehearsal.is_none() {
                    reveal_focused(native.as_deref(), &mut view.screen);
                }
                self.video_setup = Some(view);
            }
            Err(e) => {
                log::failed("Showing the video window", format!("{e:#}"));
                self.session.handle(Event::Cancelled);
                self.session
                    .flow
                    .notice("The video could not be recorded", format!("{e:#}."));
                self.panel_is_stale = true;
            }
        }
    }

    pub(super) fn press_setup(&mut self, event_loop: &ActiveEventLoop, action: SetupAction) {
        let tasks = self.session.handle(Event::Setup(action));
        self.perform(event_loop, tasks);
    }
}
