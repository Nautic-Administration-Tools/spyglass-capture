//! The audio recording beside the capture flow: its own recorder program, its commands and what
//! comes after. A locked screen or another monitor does not end it.
use super::{Session, Task};
use crate::recorder::{Recorder, Work};
use spyglass_core::{log, settings::Settings};
use spyglass_ui_model::{
    audio::{AudioEnd, AudioRecording},
    commands::CommandId,
    flow::{panel_state::PanelState, BarAction, Event},
    studio::View,
};
use std::time::{Duration, Instant, SystemTime};

pub(super) struct Running {
    state: AudioRecording,
    recorder: Recorder,
}

const NOT_RECORDED: &str = "The audio could not be recorded";

impl Session {
    /// The audio recording that runs.
    pub fn audio(&self) -> Option<&AudioRecording> {
        self.audio.as_ref().map(|a| &a.state)
    }

    /// The commands around audio. `None` for every other command.
    pub(super) fn audio_command(&mut self, command: CommandId) -> Option<Vec<Task>> {
        let tasks = match command {
            CommandId::ToggleAudio => self.toggle_audio(),
            CommandId::StopAudio => self.audio_bar(BarAction::Stop),
            CommandId::PauseAudio => self.audio_bar(BarAction::Pause),
            CommandId::ResumeAudio => self.audio_bar(BarAction::Resume),
            // A video that runs or counts down stops first. Nothing to stop: nothing happens.
            CommandId::StopRecording if !self.films() => self.audio_bar(BarAction::Stop),
            _ => return None,
        };
        Some(tasks)
    }

    /// Starts at once with the sources of last time, or stops. Without a choice by the user it
    /// opens the window where they make it.
    fn toggle_audio(&mut self) -> Vec<Task> {
        if self.audio.is_some() {
            return self.audio_bar(BarAction::Stop);
        }
        if !self.available.record_audio {
            return Vec::new();
        }
        self.reload_settings();
        let audio = &self.settings.audio;
        if audio.sources.is_empty() || !audio.consent_read {
            return vec![Task::OpenStudio(View::Audio)];
        }
        self.start_audio()
    }

    /// With the sources of the settings file, which the caller has just read.
    pub(super) fn start_audio(&mut self) -> Vec<Task> {
        if let Some(running) = &self.audio {
            if running.state.now.stopping {
                self.audio_problem =
                    Some("The last recording is still being saved. Try again in a moment.".into());
            }
            return Vec::new();
        }
        if !self.available.record_audio {
            self.audio_problem = Some("Audio cannot be recorded on this computer.".into());
            return Vec::new();
        }
        if let Some(problem) = &self.settings_problem {
            self.audio_problem = Some(problem.clone());
            return Vec::new();
        }
        let Settings { audio, .. } = &self.settings;
        if audio.sources.is_empty() {
            self.audio_problem = Some("Choose what to record first.".into());
            return Vec::new();
        }
        self.audio_problem = None;
        let job = self.store.audio_job(SystemTime::now());
        let state = AudioRecording::new(job.sources.clone());
        let started = self
            .recorder_program
            .as_ref()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|program| {
                let (work, wake) = (Work::Audio(job), self.wake.clone());
                Recorder::start(program, work, Vec::new(), self.patience, wake)
            });
        match started {
            Ok(recorder) => {
                self.audio = Some(Running { state, recorder });
                self.available.audio_now = true;
                self.changes += 1;
                Vec::new()
            }
            Err(e) => {
                log::failed("Starting the recorder for audio", &e);
                self.audio_ended(AudioRecording::not_started())
            }
        }
    }

    /// A button of the audio bar.
    pub fn audio_bar(&mut self, action: BarAction) -> Vec<Task> {
        if let Some(running) = &mut self.audio {
            if let Some(request) = running.state.bar(action) {
                running.recorder.send(&request);
            }
        }
        Vec::new()
    }

    /// Stops and saves, and lets the program end after that. False when nothing is recorded.
    pub(super) fn stop_audio_to_quit(&mut self) -> bool {
        let Some(running) = &mut self.audio else {
            return false;
        };
        running.state.quit_after = true;
        self.audio_bar(BarAction::Stop);
        true
    }

    /// News of the recorder. Returns when to look again for silence, or `None` without a
    /// recording.
    pub fn watch_audio(&mut self, now: Instant) -> (Vec<Task>, Option<Duration>) {
        let Some(running) = &mut self.audio else {
            return (Vec::new(), None);
        };
        let (events, wait) = running.recorder.look(now);
        let transcript = running.recorder.transcript().cloned();
        let mut end = None;
        for event in events {
            end = end.or(match event {
                Event::Recorder(report) => running.state.report(report),
                Event::RecorderLost { kept } => Some(running.state.lost(kept)),
                _ => None,
            });
        }
        match end {
            Some(mut end) => {
                if let (Some(transcript), AudioEnd::Saved(audio)) = (&transcript, &mut end) {
                    audio
                        .notice
                        .get_or_insert_with(|| super::ai::FOLLOWS.into());
                    self.transcript_asked(transcript, &audio.file);
                }
                (self.audio_ended(end), None)
            }
            None => (Vec::new(), Some(wait)),
        }
    }

    fn audio_ended(&mut self, end: AudioEnd) -> Vec<Task> {
        let quit = self.audio.take().is_some_and(|a| a.state.quit_after);
        self.available.audio_now = false;
        self.changes += 1;
        match end {
            AudioEnd::Saved(audio) => {
                log::note("An audio recording was saved", &[]);
                self.audio_problem = audio
                    .early
                    .then(|| "The recording ended early. What was recorded is saved.".into());
                self.audio_result = Some(Ok(audio));
            }
            AudioEnd::Discarded => {}
            AudioEnd::Failed { title, body } => {
                self.audio_problem = Some(body.clone());
                self.audio_result = Some(Err((title, body)));
            }
        }
        self.show_audio_result();
        match quit {
            true => self.run(CommandId::Quit),
            false => Vec::new(),
        }
    }

    /// The panel says how the recording ended. While a capture is under way it waits, and then it
    /// lets the panel of that capture go first.
    pub(super) fn show_audio_result(&mut self) {
        if self.audio_result.is_none() {
            return;
        }
        if !self.flow.is_idle() {
            self.audio_result_waits = true;
            return;
        }
        if self.audio_result_waits && self.flow.panel_visible {
            return;
        }
        self.audio_result_waits = false;
        match self.audio_result.take() {
            Some(Ok(audio)) => self.flow.show_audio(audio),
            Some(Err((title, body))) => self.flow.show(PanelState::notice(title, body)),
            None => {}
        }
        self.changes += 1;
    }

    /// For the answer to the studio when a start failed before the recorder ran.
    pub(super) fn say_audio_problem(&mut self) {
        if let (None, Some(why)) = (&self.audio, &self.audio_problem) {
            let why = why.clone();
            self.flow.notice(NOT_RECORDED, why);
        }
    }
}

#[cfg(test)]
mod tests;
