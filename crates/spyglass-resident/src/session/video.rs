//! The recorder program and the things that end a recording: silence, a lock, other monitors.
use super::{Session, Task};
use crate::recorder::{Patience, Recorder, Work};
use spyglass_core::{log, recording::Report};
use spyglass_ui_model::flow::{Event, VideoTarget};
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

    /// News of the recorder, and the end of a recording when the screen changes. Returns when to
    /// look again, or `None` without a recording.
    pub fn watch_recording(&mut self, now: Instant) -> (Vec<Task>, Option<Duration>) {
        let Some(recorder) = &mut self.recorder else {
            return (Vec::new(), None);
        };
        let (mut events, wait) = recorder.look(now);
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
            tasks.extend(self.handle(event));
        }
        let wait = self.recorder.as_ref().map(|_| wait.min(LOOK));
        (tasks, wait)
    }
}

#[cfg(test)]
mod tests;
