//! The window of the audio bar.
use super::{windows::reveal_hidden, App};
use crate::audio_view::{AudioView, Shown};
use spyglass_core::{log, Rect};
use winit::event_loop::ActiveEventLoop;

impl App {
    /// Shows the bar while audio is recorded, and removes it after that.
    pub(super) fn update_audio_bar(&mut self, event_loop: &ActiveEventLoop) {
        let Some(shown) = self.session.audio().map(Shown::from) else {
            self.panel_is_stale |= self.audio_bar.take().is_some();
            return;
        };
        let native = self.native.clone();
        if let Some(bar) = &mut self.audio_bar {
            // Looked at once a second: its screen may be gone.
            if bar.update(shown) {
                let place = bar.place;
                if self.monitor_of(place).is_none() {
                    if let Some(monitor) = self.main_monitor() {
                        let free = native.and_then(|n| n.work_area(&monitor).ok());
                        if let Some(bar) = &mut self.audio_bar {
                            bar.move_to(&monitor, free.unwrap_or(monitor.area));
                        }
                    }
                }
            }
            return;
        }
        let Some(monitor) = self.main_monitor() else {
            return;
        };
        let others: Vec<Rect> = self.recording.iter().map(|r| r.place).collect();
        let made = AudioView::new(
            event_loop,
            &self.proxy,
            native.as_deref(),
            &monitor,
            &others,
            shown,
            self.palette(),
        );
        match made {
            Ok(mut bar) => {
                if self.rehearsal.is_none() {
                    reveal_hidden(native.as_deref(), &mut bar.screen);
                }
                self.audio_bar = Some(bar);
                self.panel_is_stale = true;
            }
            // The key and the tray still stop it.
            Err(e) => log::failed("Showing the audio bar", format!("{e:#}")),
        }
    }
}
