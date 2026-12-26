//! The recorder program and the things that end a recording: silence, a lock, other monitors.
use super::{Session, Task};
use crate::recorder::{Patience, Recorder, Work};
use spyglass_core::{
    log,
    recording::{Report, Transcript},
    settings::Settings,
};
use spyglass_ui_model::flow::{panel_state::Content, Event, VideoChoices, VideoTarget};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

/// How often to look for a locked screen and changed monitors while recording.
const LOOK: Duration = Duration::from_millis(500);

impl Session {
    /// Makes recordings possible: `program` is the recorder, when it is installed and the system
    /// can record.
    pub fn use_recorder(&mut self, program: Option<PathBuf>) {
        self.available.record_video = program.is_some();
        self.available.record_audio = program.is_some();
        self.recorder_program = program;
    }

    pub fn set_patience(&mut self, patience: Patience) {
        self.patience = patience;
    }

    pub(super) fn start_recorder(&mut self, target: &VideoTarget) -> Vec<Task> {
        let job = self.store.video_job(target, SystemTime::now());
        let monitors = self.capture.monitors().unwrap_or_default();
        let started = self
            .recorder_program
            .as_ref()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|program| {
                let work = Work::Video(job);
                Recorder::start(program, work, monitors, self.patience, self.wake.clone())
            });
        match started {
            Ok(recorder) => {
                self.recorder = Some(recorder);
                Vec::new()
            }
            Err(e) => {
                log::failed("Starting the recorder", &e);
                let message =
                    "The recorder program could not be started. Install Spyglass again".into();
                self.handle(Event::Recorder(Report::Failed { message }))
            }
        }
    }

    pub(super) fn list_cameras(&mut self) -> Vec<Task> {
        match &self.recorder_program {
            Some(program) => {
                self.cameras = Some(crate::cameras::list(program.clone(), self.wake.clone()));
                Vec::new()
            }
            None => self.handle(Event::Cameras(Vec::new())),
        }
    }

    /// Passes the list of webcams on when it is there.
    pub(super) fn cameras_found(&mut self) -> Vec<Task> {
        let Some(found) = self.cameras.as_ref().and_then(|c| c.try_recv().ok()) else {
            return Vec::new();
        };
        self.cameras = None;
        self.handle(Event::Cameras(found))
    }

    /// Keeps the choices of the window before a video. The studio may have changed the file
    /// meanwhile, so only these settings are changed on what is there now.
    pub(super) fn remember_video(&mut self, choices: &VideoChoices) {
        choices.apply(&mut self.settings);
        self.store.set_settings(self.settings.clone());
        // A file that cannot be read is left alone. The user heard why at the start.
        let file = self.paths.settings_file();
        if let Err(e) = Settings::change_soon(&file, |newest| choices.apply(newest)) {
            log::failed("Keeping the choices for videos", e);
        }
    }

    /// News of the recorder, and the end of a recording when the screen changes. Returns when to
    /// look again, or `None` without a recording or a window before one.
    pub fn watch_recording(&mut self, now: Instant) -> (Vec<Task>, Option<Duration>) {
        if self.flow.video_setup().is_some() {
            return self.watch_video_setup();
        }
        let Some(recorder) = &mut self.recorder else {
            return (Vec::new(), None);
        };
        let (mut events, wait) = recorder.look(now);
        let transcript = recorder.transcript().cloned();
        let moved = self
            .capture
            .monitors()
            .is_ok_and(|m| !recorder.monitors.is_empty() && m != recorder.monitors);
        let stopping = self.flow.recording().is_some_and(|r| r.stopping);
        if !stopping && (moved || self.capture.is_locked()) {
            events.push(Event::Interrupted);
        }
        let mut tasks = Vec::new();
        for event in events {
            let saved = match &event {
                Event::Recorder(Report::Saved { path, .. }) => Some(path.clone()),
                Event::RecorderLost { kept } => kept.clone(),
                _ => None,
            };
            tasks.extend(self.handle(event));
            if let (Some(transcript), Some(file)) = (&transcript, saved) {
                self.video_transcript_asked(transcript, &file);
            }
        }
        let wait = self.recorder.as_ref().map(|_| wait.min(LOOK));
        (tasks, wait)
    }

    /// The area was chosen on these monitors, so a change or a lock closes the window.
    fn watch_video_setup(&mut self) -> (Vec<Task>, Option<Duration>) {
        let moved = self
            .capture
            .monitors()
            .is_ok_and(|m| !self.monitors.is_empty() && m != self.monitors);
        if moved || self.capture.is_locked() {
            return (self.handle(Event::Interrupted), None);
        }
        (Vec::new(), Some(LOOK))
    }
}

impl Session {
    fn video_transcript_asked(&mut self, transcript: &Transcript, file: &std::path::Path) {
        if let Some(Content::Video(video)) = self.flow.panel.as_mut().map(|p| &mut p.content) {
            video
                .notice
                .get_or_insert_with(|| super::ai::FOLLOWS.into());
        }
        self.transcript_asked(transcript, file);
    }
}

#[cfg(test)]
mod tests;
