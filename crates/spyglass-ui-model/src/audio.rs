//! An audio recording. It runs beside the capture flow, so that the user can take pictures and
//! record videos during a meeting. It holds no windows and starts no work.
use crate::flow::{panel_state::Audio, BarAction};
use spyglass_core::{
    audio::{AudioNow, AudioSource},
    recording::{Report, Request},
};
use std::path::PathBuf;

/// The recording that runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioRecording {
    pub now: AudioNow,
    /// The bar asks whether to discard.
    pub asking_discard: bool,
    /// Quit was asked, so the program ends when the file is safe.
    pub quit_after: bool,
    /// The recorder said why it cannot go on. What it wrote is looked at when it has ended.
    failed: Option<String>,
}

/// How a recording ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEnd {
    Saved(Audio),
    Discarded,
    /// Nothing could be kept.
    Failed {
        title: &'static str,
        body: String,
    },
}

const NOT_RECORDED: &str = "The audio could not be recorded";

impl AudioRecording {
    pub fn new(sources: Vec<AudioSource>) -> Self {
        Self {
            now: AudioNow {
                levels: vec![0; sources.len()],
                sources,
                ..AudioNow::default()
            },
            ..Self::default()
        }
    }

    /// Stops and saves. Nothing when it is ending already.
    pub fn stop(&mut self) -> Option<Request> {
        if self.now.stopping {
            return None;
        }
        self.now.stopping = true;
        self.asking_discard = false;
        Some(Request::Stop)
    }

    /// A button of the bar, or a command of the same name.
    pub fn bar(&mut self, action: BarAction) -> Option<Request> {
        if action == BarAction::Stop {
            return self.stop();
        }
        if self.now.stopping {
            return None;
        }
        match action {
            BarAction::Pause if !self.now.paused => {
                self.now.paused = true;
                self.now.levels.fill(0);
                Some(Request::Pause)
            }
            BarAction::Resume if self.now.paused => {
                self.now.paused = false;
                Some(Request::Resume)
            }
            BarAction::Discard => {
                self.asking_discard = true;
                None
            }
            BarAction::KeepRecording => {
                self.asking_discard = false;
                None
            }
            BarAction::ReallyDiscard if self.asking_discard => {
                self.now.stopping = true;
                Some(Request::Discard)
            }
            _ => None,
        }
    }

    pub fn report(&mut self, report: Report) -> Option<AudioEnd> {
        match report {
            Report::Started { notice } => {
                self.now.started = true;
                self.now.notice = notice;
            }
            Report::Time { ms } => self.now.ms = ms,
            // A report from before the pause can still arrive.
            Report::Levels { levels } if !self.now.paused => self.now.levels = levels,
            Report::Notice { text } => self.now.notice = text,
            Report::SavedAudio { path, ms, .. } => {
                return Some(AudioEnd::Saved(Audio {
                    id: 0,
                    file: path,
                    ms,
                    early: false,
                    notice: self.now.notice.take(),
                }))
            }
            Report::Discarded => return Some(AudioEnd::Discarded),
            Report::Failed { message } => self.failed = Some(message),
            Report::Levels { .. }
            | Report::Ready
            | Report::Saved { .. }
            | Report::Sources { .. }
            | Report::Cameras { .. } => {}
        }
        None
    }

    /// The recorder ended or stopped answering. `kept` is what could be saved.
    pub fn lost(&mut self, kept: Option<PathBuf>) -> AudioEnd {
        match (kept, self.failed.take()) {
            (Some(file), failed) => AudioEnd::Saved(Audio {
                id: 0,
                file,
                ms: self.now.ms,
                early: true,
                notice: failed,
            }),
            (None, Some(why)) => AudioEnd::Failed {
                title: NOT_RECORDED,
                body: format!("{why}. Start it again."),
            },
            (None, None) => AudioEnd::Failed {
                title: "The audio recording stopped unexpectedly",
                body: "Nothing could be saved. Start it again.".into(),
            },
        }
    }

    /// The program that records could not be started.
    pub fn not_started() -> AudioEnd {
        AudioEnd::Failed {
            title: NOT_RECORDED,
            body: "The recorder program could not be started. Install Spyglass again.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_discard_and_stop() {
        let mut a = AudioRecording::new(vec![AudioSource::DefaultMicrophone]);
        assert_eq!(a.bar(BarAction::Pause), Some(Request::Pause));
        a.report(Report::Levels { levels: vec![90] });
        assert_eq!(a.now.levels, [0]);
        assert_eq!(a.bar(BarAction::Pause), None);
        assert_eq!(a.bar(BarAction::Resume), Some(Request::Resume));
        assert_eq!(a.bar(BarAction::ReallyDiscard), None, "it asks first");
        a.bar(BarAction::Discard);
        assert_eq!(a.stop(), Some(Request::Stop));
        assert!(!a.asking_discard);
        assert_eq!(a.stop(), None);
        assert_eq!(a.bar(BarAction::Pause), None);
    }

    #[test]
    fn the_end_is_saved_kept_or_explained() {
        let mut a = AudioRecording::new(Vec::new());
        a.report(Report::Time { ms: 5000 });
        assert!(a
            .report(Report::Failed {
                message: "The disk is full".into()
            })
            .is_none());
        let AudioEnd::Saved(kept) = a.clone().lost(Some("a.m4a".into())) else {
            panic!("kept");
        };
        assert!(kept.early && kept.ms == 5000);
        let AudioEnd::Failed { body, .. } = a.lost(None) else {
            panic!("failed");
        };
        assert_eq!(body, "The disk is full. Start it again.");
    }
}
