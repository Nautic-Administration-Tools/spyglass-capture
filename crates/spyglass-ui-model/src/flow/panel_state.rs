//! What the next-step panel says and offers.
use crate::{
    advice::Advice,
    commands::{self, Available, Command, CommandId, Group},
    hooks::Capture,
    hotkeys::{self, Binding, KeyFix},
    icons::Icon,
};
use spyglass_core::recording::length_text;
use std::path::PathBuf;
use std::time::Duration;

/// Said when the user wants the file too early. Gone as soon as the file is there.
pub const STILL_SAVING: &str = "Still saving. Try again in a moment.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAction {
    Run(CommandId),
    Fix(KeyFix),
    /// The button at this place in `PanelState::buttons`.
    Notice(usize),
    Close,
}

/// One background step of a capture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// This step does not exist here.
    #[default]
    Off,
    Working,
    Done,
    Failed(String),
}

impl Step {
    pub fn failed(&self) -> Option<&str> {
        match self {
            Step::Failed(why) => Some(why),
            _ => None,
        }
    }
}

impl From<Result<(), String>> for Step {
    fn from(result: Result<(), String>) -> Self {
        result.map_or_else(Step::Failed, |()| Step::Done)
    }
}

#[derive(Clone, Debug)]
pub enum Content {
    Image(Capture),
    /// `text` is `None` while it is being read.
    Text {
        capture: Capture,
        text: Option<String>,
    },
    Video(Video),
    Audio(Audio),
    Notice {
        title: String,
        body: String,
        /// Buttons below the message.
        fixes: Vec<(KeyFix, String)>,
    },
}

/// A finished recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub id: u64,
    pub file: PathBuf,
    /// 0 when not known.
    pub width: u32,
    pub height: u32,
    pub ms: u64,
    /// The recorder ended unexpectedly, so the end may be missing.
    pub early: bool,
    /// What the recording lacks, such as sound.
    pub notice: Option<String>,
}

/// A finished audio recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audio {
    pub id: u64,
    pub file: PathBuf,
    pub ms: u64,
    /// The recorder ended unexpectedly, so the end may be missing.
    pub early: bool,
    /// What the recording lacks, or why it ended early.
    pub notice: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Working,
    Good,
    Bad,
}

#[derive(Clone, Debug)]
pub struct PanelState {
    pub content: Content,
    pub save: Step,
    pub clipboard: Step,
    /// The result of the last action, such as "Saved as". It replaces the normal text.
    pub message: Option<Result<String, String>>,
    /// The file is safe, but not in the chosen folder. Says where.
    pub rescued: Option<String>,
    /// A notice with good news.
    pub good: bool,
    /// Buttons of a notice, such as "Open". The shell knows what each does.
    pub buttons: Vec<(Icon, String)>,
    /// Closes by itself after this long, also with buttons. `None`: the usual time, and a panel
    /// with buttons stays.
    pub closes_after: Option<Duration>,
}

impl PanelState {
    pub fn image(capture: Capture, save: Step, clipboard: Step) -> Self {
        Self {
            content: Content::Image(capture),
            save,
            clipboard,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }
    pub fn text(capture: Capture) -> Self {
        let content = Content::Text {
            capture,
            text: None,
        };
        Self {
            content,
            save: Step::Off,
            clipboard: Step::Working,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }
    pub fn notice(title: &str, body: String) -> Self {
        let content = Content::Notice {
            title: title.into(),
            body,
            fixes: Vec::new(),
        };
        Self {
            content,
            save: Step::Off,
            clipboard: Step::Off,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }

    /// Says why the capture key does not work and offers ways out.
    pub fn key_problem(binding: &Binding, snipping_tool_has_key: bool) -> Self {
        let (title, body) = hotkeys::problem_text(binding, snipping_tool_has_key);
        let fixes = KeyFix::offers(snipping_tool_has_key);
        let content = Content::Notice { title, body, fixes };
        Self {
            content,
            save: Step::Off,
            clipboard: Step::Off,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }

    /// Explains a limit of the system, with one way on.
    pub fn advice(advice: Advice) -> Self {
        let words = advice.words(&spyglass_platform::NAMES);
        let mut state = Self::notice(words.title, words.body);
        if let Content::Notice { fixes, .. } = &mut state.content {
            fixes.extend(words.step);
        }
        state
    }

    pub fn video(video: Video) -> Self {
        Self {
            content: Content::Video(video),
            save: Step::Done,
            clipboard: Step::Off,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }

    pub fn audio(audio: Audio) -> Self {
        Self {
            content: Content::Audio(audio),
            save: Step::Done,
            clipboard: Step::Off,
            message: None,
            rescued: None,
            good: false,
            buttons: Vec::new(),
            closes_after: None,
        }
    }

    /// The finished video or audio file that the panel is about.
    pub fn file(&self) -> Option<&std::path::Path> {
        match &self.content {
            Content::Video(video) => Some(&video.file),
            Content::Audio(audio) => Some(&audio.file),
            _ => None,
        }
    }

    pub fn capture(&self) -> Option<&Capture> {
        match &self.content {
            Content::Image(capture) | Content::Text { capture, .. } => Some(capture),
            Content::Video(_) | Content::Audio(_) | Content::Notice { .. } => None,
        }
    }

    /// The number of the capture or video that the panel is about.
    pub fn id(&self) -> Option<u64> {
        match &self.content {
            Content::Video(video) => Some(video.id),
            Content::Audio(audio) => Some(audio.id),
            _ => self.capture().map(|c| c.id),
        }
    }

    /// A panel with a problem stays until the user closes it.
    pub fn stays(&self) -> bool {
        let waits = !self.buttons.is_empty() && self.closes_after.is_none();
        waits || self.status().0 != Tone::Good
    }

    /// The actions for this content, from the one command list.
    pub fn actions(&self, available: Available) -> Vec<&'static Command> {
        if self.file().is_some() {
            return [
                CommandId::Edit,
                CommandId::Play,
                CommandId::ShowInFolder,
                CommandId::Copy,
            ]
            .map(commands::get)
            .to_vec();
        }
        commands::in_group(Group::Result, available)
            .filter(|c| match &self.content {
                Content::Image(_) => true,
                Content::Text { text, .. } => c.id == CommandId::Copy && text.is_some(),
                Content::Video(_) | Content::Audio(_) | Content::Notice { .. } => false,
            })
            .collect()
    }

    /// The heading and the sentence below it.
    pub fn status(&self) -> (Tone, String, String) {
        let (tone, title, body): (_, &str, String) = match &self.content {
            Content::Notice { title, body, .. } => (
                if self.good { Tone::Good } else { Tone::Bad },
                title,
                body.clone(),
            ),
            Content::Text { text: None, .. } => (Tone::Working, "Reading the text", String::new()),
            Content::Text {
                text: Some(text), ..
            } => match &self.clipboard {
                Step::Failed(why) => (
                    Tone::Bad,
                    "Not copied",
                    format!("{why}. Choose Copy to try again."),
                ),
                Step::Working => (Tone::Working, "Copying the text", String::new()),
                _ => (Tone::Good, "Text copied", first_lines(text)),
            },
            Content::Image(_) => self.image_status(),
            Content::Video(video) => self.video_status(video),
            Content::Audio(audio) => self.audio_status(audio),
        };
        match &self.message {
            Some(Ok(text)) if tone != Tone::Bad => (Tone::Good, text.clone(), body),
            Some(Err(text)) => (Tone::Bad, "Not saved".into(), text.clone()),
            _ => (tone, title.into(), body),
        }
    }

    fn video_status(&self, video: &Video) -> (Tone, &'static str, String) {
        let length = length_text(video.ms);
        let body = match &video.notice {
            Some(notice) => format!("{length}. {notice}."),
            None => length,
        };
        match &self.clipboard {
            Step::Failed(why) => (
                Tone::Bad,
                "Not copied",
                format!("{why}. The video is saved."),
            ),
            _ if video.early => (
                Tone::Bad,
                "Recording stopped early",
                "What was recorded up to then is saved. Play it to check the end.".into(),
            ),
            Step::Working => (Tone::Working, "Copying the video", body),
            Step::Done => (Tone::Good, "Video copied", body),
            Step::Off => (Tone::Good, "Video saved", body),
        }
    }

    fn audio_status(&self, audio: &Audio) -> (Tone, &'static str, String) {
        let length = length_text(audio.ms);
        let body = match &audio.notice {
            Some(notice) => format!("{length}. {notice}."),
            None => length,
        };
        match &self.clipboard {
            Step::Failed(why) => (
                Tone::Bad,
                "Not copied",
                format!("{why}. The audio is saved."),
            ),
            _ if audio.early => (
                Tone::Bad,
                "Recording stopped early",
                "What was recorded up to then is saved. Play it to check the end.".into(),
            ),
            Step::Working => (Tone::Working, "Copying the audio", body),
            Step::Done => (Tone::Good, "Audio copied", body),
            Step::Off => (Tone::Good, "Audio saved", body),
        }
    }

    fn image_status(&self) -> (Tone, &'static str, String) {
        let paste = || "Paste it anywhere.".to_owned();
        match (&self.save, &self.clipboard) {
            (Step::Failed(save), Step::Failed(copy)) => (
                Tone::Bad,
                "Not saved and not copied",
                format!("{save}. {copy}. The capture is still here. Choose Copy to try again."),
            ),
            (Step::Failed(why), Step::Off | Step::Working) => (
                Tone::Bad,
                "Not saved",
                format!("{why}. The capture is still here. Choose Save as to keep it."),
            ),
            (Step::Failed(why), _) => (
                Tone::Bad,
                "Copied, but not saved",
                format!("{why}. The capture is on the clipboard and in this panel."),
            ),
            (save, Step::Failed(why)) => {
                let safe = if *save == Step::Done {
                    "saved"
                } else {
                    "still here"
                };
                (
                    Tone::Bad,
                    "Not copied",
                    format!("{why}. The capture is {safe}. Choose Copy to try again."),
                )
            }
            (Step::Done, _) if self.rescued.is_some() => (
                Tone::Bad,
                "Saved in another folder",
                self.rescued.clone().unwrap_or_default(),
            ),
            (Step::Done, Step::Off) => (Tone::Good, "Saved", String::new()),
            (Step::Working, Step::Off) => (Tone::Working, "Saving", String::new()),
            (Step::Off, Step::Off) => (Tone::Good, "Captured", String::new()),
            (_, Step::Working) => (Tone::Working, "Copying", String::new()),
            (Step::Working, _) => (Tone::Working, "Copied, saving", paste()),
            (Step::Done, _) => (Tone::Good, "Copied and saved", paste()),
            (Step::Off, _) => (Tone::Good, "Copied", paste()),
        }
    }
}

fn first_lines(text: &str) -> String {
    const LIMIT: usize = 90;
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= LIMIT {
        return joined;
    }
    let short: String = joined.chars().take(LIMIT).collect();
    format!("{}…", short.trim_end())
}
