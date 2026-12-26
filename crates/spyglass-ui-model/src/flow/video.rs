//! The part of the flow around videos: the window with the choices, countdown, the recording itself and what comes after.
use super::{
    panel_state::{Audio, PanelState, Step, Video},
    BarAction, Effect, Flow, Phase, SetupAction, VideoSetup, VideoTarget,
};
use crate::{
    commands::CommandId,
    selection::{Choice, Source},
};
use spyglass_core::{
    recording::{Report, Request},
    Rect,
};
use spyglass_platform::Monitor;
use std::path::PathBuf;

/// A recording that runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recording {
    pub area: Rect,
    /// The recorder said that the first picture is in the file.
    pub started: bool,
    pub paused: bool,
    /// The bar asks whether to discard.
    pub asking_discard: bool,
    /// Stop or discard was asked, and the recorder completes the file.
    pub stopping: bool,
    pub ms: u64,
    /// What is missing, such as sound.
    pub notice: Option<String>,
    quit_after: bool,
}

/// Whether a command starts some capture. During a recording its key stops the recording.
fn captures(command: CommandId) -> bool {
    matches!(
        command,
        CommandId::CaptureRegion
            | CommandId::CaptureWindow
            | CommandId::CaptureFullScreen
            | CommandId::CaptureText
            | CommandId::CaptureLastRegion
            | CommandId::CaptureAllScreens
            | CommandId::CaptureDelayed
            | CommandId::CaptureVideo
    )
}

impl Flow {
    pub fn recording(&self) -> Option<&Recording> {
        match &self.phase {
            Phase::Recording(recording) => Some(recording),
            _ => None,
        }
    }

    /// The panel has a capture or a video that can be shown again.
    pub fn has_result(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.id().is_some())
    }

    /// The file of the finished video or audio in the panel.
    pub(super) fn result_file(&self) -> Option<PathBuf> {
        Some(self.panel.as_ref()?.file()?.to_owned())
    }

    /// Shows a finished audio recording. It does not come through the phases of a capture.
    pub fn show_audio(&mut self, mut audio: Audio) {
        audio.id = self.next_id;
        self.next_id += 1;
        self.show(PanelState::audio(audio));
    }

    pub(super) fn copy_file(&mut self) -> Vec<Effect> {
        let file = self.result_file();
        let Some((panel, file)) = self.panel.as_mut().zip(file) else {
            return Vec::new();
        };
        panel.clipboard = Step::Working;
        let id = panel.id().unwrap_or_default();
        vec![Effect::CopyFile { id, file }]
    }

    /// Commands that mean something else around videos. `None`: the usual meaning.
    pub(super) fn run_around_video(&mut self, command: CommandId) -> Option<Vec<Effect>> {
        match command {
            CommandId::Play => Some(
                self.result_file()
                    .map(Effect::PlayFile)
                    .into_iter()
                    .collect(),
            ),
            CommandId::ShowInFolder => Some(
                self.result_file()
                    .map(Effect::ShowFile)
                    .into_iter()
                    .collect(),
            ),
            _ => match &self.phase {
                Phase::Recording(_) if captures(command) || command == CommandId::StopRecording => {
                    Some(self.stop_recording())
                }
                Phase::SettingUpVideo(_)
                    if captures(command) || command == CommandId::StopRecording =>
                {
                    self.phase = Phase::Idle;
                    Some(Vec::new())
                }
                // The key again takes it back, before anything is recorded.
                Phase::CountingVideo(_)
                    if captures(command) || command == CommandId::StopRecording =>
                {
                    self.phase = Phase::Idle;
                    Some(Self::call_off_video())
                }
                _ => None,
            },
        }
    }

    pub(super) fn count_down_video(&mut self, choice: Choice, monitors: &[Monitor]) -> Vec<Effect> {
        // A video shows one screen: the one with most of the choice.
        let size = |r: &Rect| u64::from(r.width) * u64::from(r.height);
        let parts = monitors
            .iter()
            .filter_map(|m| m.area.intersect(&choice.area));
        let area = parts.max_by_key(size).unwrap_or(choice.area);
        let (app, window_title) = match choice.source {
            Source::Window { title, app } => (app, title),
            _ => Default::default(),
        };
        let target = VideoTarget {
            area,
            app,
            window_title,
        };
        if !self.video.ask_first {
            let mut effects = vec![Effect::HideOverlay];
            effects.extend(self.start_video(target));
            return effects;
        }
        self.panel_visible = false;
        let setup = VideoSetup::new(target, self.video.clone());
        self.phase = Phase::SettingUpVideo(Box::new(setup));
        vec![Effect::HideOverlay, Effect::ListCameras]
    }

    /// The recorder is prepared only now, so no camera and no microphone opens before.
    fn start_video(&mut self, target: VideoTarget) -> Vec<Effect> {
        self.panel_visible = false;
        if self.video.countdown == 0 {
            self.phase = Phase::Recording(Box::new(Recording {
                area: target.area,
                ..Recording::default()
            }));
            // The recorder takes `Go` as soon as everything is open.
            return vec![
                Effect::PrepareRecording(target),
                Effect::Record(Request::Go),
            ];
        }
        self.phase = Phase::CountingVideo(Box::new(target.clone()));
        // The recorder last: when it cannot start, its failure ends a countdown that is there.
        vec![Effect::StartCountdown, Effect::PrepareRecording(target)]
    }

    /// A control of the window before a video.
    pub(super) fn set_up(&mut self, action: SetupAction) -> Vec<Effect> {
        let Phase::SettingUpVideo(setup) = &mut self.phase else {
            return Vec::new();
        };
        match action {
            SetupAction::Cancel => {
                self.phase = Phase::Idle;
                Vec::new()
            }
            SetupAction::Record => {
                let (target, choices) = (setup.target.clone(), setup.choices.clone());
                self.video = choices.clone();
                // First, so the recorder gets these choices.
                let mut effects = vec![Effect::RememberVideo(choices)];
                effects.extend(self.start_video(target));
                effects
            }
            change => {
                setup.change(change);
                Vec::new()
            }
        }
    }

    /// The window before a video, while it is open.
    pub fn video_setup(&self) -> Option<&VideoSetup> {
        match &self.phase {
            Phase::SettingUpVideo(setup) => Some(setup),
            _ => None,
        }
    }

    /// The recorder waits and throws away what it prepared.
    pub(super) fn call_off_video() -> Vec<Effect> {
        vec![Effect::Record(Request::Discard), Effect::StopCountdown]
    }

    pub(super) fn begin_recording(&mut self) -> Vec<Effect> {
        let Phase::CountingVideo(target) = std::mem::take(&mut self.phase) else {
            return Vec::new();
        };
        self.panel_visible = false;
        self.phase = Phase::Recording(Box::new(Recording {
            area: target.area,
            ..Recording::default()
        }));
        vec![Effect::StopCountdown, Effect::Record(Request::Go)]
    }

    /// Stops and saves. Nothing when no recording runs or it is ending already.
    pub(super) fn stop_recording(&mut self) -> Vec<Effect> {
        if matches!(self.phase, Phase::SettingUpVideo(_)) {
            self.phase = Phase::Idle;
            return Vec::new();
        }
        if matches!(self.phase, Phase::CountingVideo(_)) {
            self.phase = Phase::Idle;
            return Self::call_off_video();
        }
        let Phase::Recording(recording) = &mut self.phase else {
            return Vec::new();
        };
        if recording.stopping {
            return Vec::new();
        }
        recording.stopping = true;
        recording.asking_discard = false;
        vec![Effect::Record(Request::Stop)]
    }

    /// For Quit: stops a recording first and ends the program when the video is safe. `None` when
    /// nothing is being recorded.
    pub fn stop_to_quit(&mut self) -> Option<Vec<Effect>> {
        let Phase::Recording(recording) = &mut self.phase else {
            return None;
        };
        recording.quit_after = true;
        Some(self.stop_recording())
    }

    pub(super) fn bar(&mut self, action: BarAction) -> Vec<Effect> {
        if action == BarAction::Stop {
            return self.stop_recording();
        }
        let Phase::Recording(recording) = &mut self.phase else {
            return Vec::new();
        };
        if recording.stopping {
            return Vec::new();
        }
        match action {
            BarAction::Pause if !recording.paused => {
                recording.paused = true;
                vec![Effect::Record(Request::Pause)]
            }
            BarAction::Resume if recording.paused => {
                recording.paused = false;
                vec![Effect::Record(Request::Resume)]
            }
            BarAction::Discard => {
                recording.asking_discard = true;
                Vec::new()
            }
            BarAction::KeepRecording => {
                recording.asking_discard = false;
                Vec::new()
            }
            BarAction::ReallyDiscard if recording.asking_discard => {
                recording.stopping = true;
                vec![Effect::Record(Request::Discard)]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn recorder(&mut self, report: Report) -> Vec<Effect> {
        if let (Phase::CountingVideo(_), Report::Failed { message }) = (&self.phase, &report) {
            let message = message.clone();
            return self.not_prepared(&message);
        }
        let Phase::Recording(recording) = &mut self.phase else {
            return Vec::new();
        };
        match report {
            Report::Started { notice } => {
                recording.started = true;
                recording.notice = notice;
                Vec::new()
            }
            Report::Time { ms } => {
                recording.ms = ms;
                Vec::new()
            }
            Report::Saved {
                path,
                width,
                height,
                ms,
            } => {
                let video = Video {
                    id: 0,
                    file: path,
                    width,
                    height,
                    ms,
                    early: false,
                    notice: recording.notice.clone(),
                };
                self.finished(Some(video))
            }
            Report::Discarded => self.finished(None),
            Report::Notice { text } => {
                recording.notice = text;
                Vec::new()
            }
            // `Ready` needs no answer: `Go` follows the countdown anyway. The others are reports of
            // an audio recording, which does not come here.
            Report::Ready
            | Report::SavedAudio { .. }
            | Report::Sources { .. }
            | Report::Cameras { .. }
            | Report::Levels { .. } => Vec::new(),
            Report::Failed { message } => {
                let effects = self.finished(None);
                self.could_not_record(&message);
                effects
            }
        }
    }

    /// The recorder failed during the countdown, which stops.
    fn not_prepared(&mut self, why: &str) -> Vec<Effect> {
        self.phase = Phase::Idle;
        self.could_not_record(why);
        vec![Effect::StopCountdown]
    }

    fn could_not_record(&mut self, why: &str) {
        self.notice(
            "The video could not be recorded",
            format!("{why}. Press the capture key to try again."),
        );
    }

    pub(super) fn recorder_lost(&mut self, kept: Option<PathBuf>) -> Vec<Effect> {
        if matches!(self.phase, Phase::CountingVideo(_)) {
            return self.not_prepared("The recorder ended unexpectedly");
        }
        let Phase::Recording(recording) = &self.phase else {
            return Vec::new();
        };
        let video = kept.map(|file| Video {
            id: 0,
            file,
            width: 0,
            height: 0,
            ms: recording.ms,
            early: true,
            notice: None,
        });
        let nothing = video.is_none();
        let effects = self.finished(video);
        if nothing {
            self.notice(
                "The recording stopped unexpectedly",
                "Nothing could be saved. Try recording again.".into(),
            );
        }
        effects
    }

    fn finished(&mut self, video: Option<Video>) -> Vec<Effect> {
        let quit = self.recording().is_some_and(|r| r.quit_after);
        self.phase = Phase::Idle;
        if let Some(mut video) = video {
            video.id = self.next_id;
            self.next_id += 1;
            self.show(PanelState::video(video));
        }
        quit.then_some(Effect::QuitNow).into_iter().collect()
    }
}
