//! What the two programs say to each other. The resident starts the studio with arguments and the
//! studio asks the resident questions over `link`.
use crate::{
    advice::Advice,
    commands::{Available, CommandId},
    hotkeys::{Binding, KeyFix},
    link,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use spyglass_core::{ai::AgentRights, audio::AudioNow, Rect};
use std::path::{Path, PathBuf};

/// Names for `link`.
pub const RESIDENT: &str = "spyglass";
pub const STUDIO: &str = "spyglass-studio";
/// Starts the resident without opening a window.
pub const BACKGROUND: &str = "--background";

/// The windows this version of the studio has. Setting a field to true makes the command appear in
/// the tray, the panel, the home window and search of both programs.
pub const WINDOWS: Available = Available {
    editor: true,
    share: true,
    history: true,
    settings: true,
    screen_capture: false,
    window_list: false,
    text_recognition: false,
    save_as: false,
    only_picks: false,
    never_on_top: false,
    record_video: false,
    recording_now: false,
    record_audio: false,
    audio_now: false,
};

/// A window of the studio. `Edit` and `Share` get the saved original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Home,
    /// The editor with the library, and no capture chosen yet.
    Editor,
    History,
    Settings,
    /// What Spyglass is, what is new and how to support it.
    About,
    /// Choose the sources of an audio recording, start it and follow it.
    Audio,
    Edit(PathBuf),
    Share(PathBuf),
    /// What runs, waits and failed in the background.
    Work,
    /// The rules of a folder, and which folder when it is known.
    Rules(Option<PathBuf>),
}

impl View {
    /// The view behind a command. `None` for commands the resident runs itself, and for a capture
    /// that has no file yet.
    pub fn of(command: CommandId, file: Option<&Path>) -> Option<Self> {
        Some(match command {
            CommandId::OpenHome => Self::Home,
            CommandId::OpenEditor => Self::Editor,
            CommandId::OpenHistory => Self::History,
            CommandId::OpenSettings => Self::Settings,
            CommandId::RecordAudio => Self::Audio,
            CommandId::OpenWork => Self::Work,
            CommandId::OpenRules => Self::Rules(None),
            CommandId::Edit => Self::Edit(file?.into()),
            CommandId::Share => Self::Share(file?.into()),
            _ => return None,
        })
    }

    pub fn arguments(&self) -> Vec<std::ffi::OsString> {
        match self {
            Self::Home => vec!["home".into()],
            Self::Editor => vec!["editor".into()],
            Self::History => vec!["history".into()],
            Self::Settings => vec!["settings".into()],
            Self::About => vec!["about".into()],
            Self::Audio => vec!["audio".into()],
            Self::Edit(file) => vec!["edit".into(), file.into()],
            Self::Share(file) => vec!["share".into(), file.into()],
            Self::Work => vec!["work".into()],
            Self::Rules(folder) => {
                let mut words = vec!["rules".into()];
                words.extend(folder.iter().map(Into::into));
                words
            }
        }
    }

    /// Without arguments somebody started the studio by hand, so they want the editor.
    pub fn parse(arguments: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let name = arguments.next().unwrap_or_else(|| "editor".into());
        let mut file = || {
            arguments
                .next()
                .map(PathBuf::from)
                .context("The capture is missing")
        };
        match name.to_str() {
            Some("home") => Ok(Self::Home),
            Some("editor") => Ok(Self::Editor),
            Some("history") => Ok(Self::History),
            Some("settings") => Ok(Self::Settings),
            Some("about") => Ok(Self::About),
            Some("audio") => Ok(Self::Audio),
            Some("work") => Ok(Self::Work),
            Some("rules") => Ok(Self::Rules(arguments.next().map(PathBuf::from))),
            Some("edit") => Ok(Self::Edit(file()?)),
            Some("share") => Ok(Self::Share(file()?)),
            _ => anyhow::bail!("Unknown window {}", name.display()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Question {
    Run(CommandId),
    Status,
    FixKeys(KeyFix),
    /// The studio changed the settings file.
    ReloadSettings,
    /// The studio records a new key. Repeat it often: the keys come back by themselves a moment after
    /// the last time, so they also work again when the studio is gone.
    PauseKeys,
    ResumeKeys,
    /// Starts an audio recording with the sources in the settings file. The studio saves them first.
    StartAudio,
}

/// The answer to every question.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub keys: Vec<Binding>,
    pub available: Available,
    /// Windows gives Print Screen to Snipping Tool, and Spyglass can change that.
    pub snipping_tool_has_key: bool,
    pub has_capture: bool,
    pub has_tray: bool,
    /// Pressed since the last `PauseKeys`. Windows gives Print Screen to no window, so the resident
    /// listens for it.
    pub recorded: Option<String>,
    /// The result of the last key fix.
    pub note: Option<String>,
    /// `note` tells of a problem. Show it as a warning and not with a check mark.
    pub note_is_bad: bool,
    /// A limit of the system that the user should know. Show `Advice::words` with its one button,
    /// which asks `Question::FixKeys`.
    pub advice: Option<Advice>,
    /// The system gives out the keys. Then they cannot be recorded or changed here: offer
    /// `KeyFix::ChooseInSystem` instead.
    pub system_decides_keys: bool,
    /// The audio recording that runs. The commands `StopAudio`, `PauseAudio` and `ResumeAudio`
    /// steer it.
    pub audio: Option<AudioNow>,
    /// Why the last audio recording did not start or ended early.
    pub audio_problem: Option<String>,
    /// The system cannot start Spyglass at sign-in although the settings ask for it: why, in one
    /// sentence.
    pub start_with_system_problem: Option<String>,
}

/// What one thing needs that an AI assistant asks for. The switches are in `AgentRights`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Right {
    /// Only that assistants are let in at all.
    Any,
    Look,
    Work,
    Capture,
    Change,
    Never,
}

impl Right {
    pub fn allowed(self, rights: &AgentRights) -> bool {
        rights.on
            && match self {
                Self::Any => true,
                Self::Look => rights.look,
                Self::Work => rights.work,
                Self::Capture => rights.capture,
                Self::Change => rights.change,
                Self::Never => false,
            }
    }

    /// What to tell an assistant that may not. It names the switch to turn on.
    pub fn refusal(self, rights: &AgentRights) -> String {
        const PLACE: &str = "in Settings > Text and AI > Assistants";
        let switch = match self {
            _ if !rights.on => "Let AI assistants use Spyglass",
            Self::Look => "Assistants may look at captures and text",
            Self::Work => "Assistants may read and transcribe files",
            Self::Capture => "Assistants may capture and record",
            Self::Change => "Assistants may change and delete",
            Self::Any | Self::Never => return "Assistants cannot do this.".into(),
        };
        format!("Not allowed. The user has to turn on \"{switch}\" {PLACE}.")
    }
}

/// Every command has a right here, so a new command cannot be forgotten.
pub fn right_of(command: CommandId) -> Right {
    use CommandId as C;
    match command {
        C::CaptureRegion
        | C::CaptureWindow
        | C::CaptureFullScreen
        | C::CaptureText
        | C::CaptureLastRegion
        | C::CaptureAllScreens
        | C::CaptureDelayed
        | C::CaptureVideo
        | C::RecordAudio
        | C::ToggleAudio
        | C::StopRecording
        | C::StopAudio
        | C::PauseAudio
        | C::ResumeAudio => Right::Capture,
        // Replaces what the user has on the clipboard.
        C::Copy => Right::Change,
        C::Edit
        | C::Pin
        | C::Play
        | C::ShowInFolder
        | C::ShowPanel
        | C::OpenHome
        | C::OpenEditor
        | C::OpenHistory
        | C::OpenWork
        | C::OpenRules
        | C::OpenSettings
        | C::OpenHelp
        | C::OpenLogFolder => Right::Look,
        // Sending away, writing files anywhere and ending the program stay with the user.
        C::SaveAs | C::Share | C::Quit => Right::Never,
    }
}

/// The part of the screen an assistant wants. Positions are pixels of the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScreenArea {
    #[default]
    All,
    /// Counted from 1.
    Monitor(usize),
    Region(Rect),
}

/// What `spyglass-ai mcp` asks the resident for an assistant. The resident checks the switches too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AssistantQuestion {
    Capture(ScreenArea),
    RecordVideo(ScreenArea),
    RecordAudio,
    Stop { video: bool, audio: bool },
    Recording,
    Open(PathBuf),
    Run(CommandId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistantRequest {
    pub assistant: AssistantQuestion,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoNow {
    pub counting_down: bool,
    pub started: bool,
    pub paused: bool,
    pub stopping: bool,
    pub ms: u64,
    pub notice: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantAnswer {
    /// Why it was not done: one sentence.
    pub problem: Option<String>,
    /// The new capture.
    pub file: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub video: Option<VideoNow>,
    pub audio: Option<AudioNow>,
}

pub fn ask_assistant(folder: &Path, question: AssistantQuestion) -> Result<AssistantAnswer> {
    let request = AssistantRequest {
        assistant: question,
    };
    let answer = link::ask(folder, RESIDENT, &serde_json::to_string(&request)?)?;
    Ok(serde_json::from_str(&answer)?)
}

pub fn ask_resident(folder: &Path, question: &Question) -> Result<Status> {
    let answer = link::ask(folder, RESIDENT, &serde_json::to_string(question)?)?;
    Ok(serde_json::from_str(&answer)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_right_and_some_are_never_for_assistants() {
        let all = AgentRights {
            on: true,
            look: true,
            work: true,
            capture: true,
            change: true,
            folders: Vec::new(),
        };
        let never: Vec<_> = crate::commands::COMMANDS
            .iter()
            .filter(|c| !right_of(c.id).allowed(&all))
            .map(|c| c.name)
            .collect();
        assert_eq!(never, ["result.save-as", "result.share", "app.quit"]);
        let off = AgentRights { on: false, ..all };
        assert!(!Right::Look.allowed(&off) && !Right::Any.allowed(&off));
    }

    #[test]
    fn views_survive_the_command_line() {
        let file = PathBuf::from("captures/Berth 9 – été.png");
        for view in [
            View::Home,
            View::Editor,
            View::Settings,
            View::About,
            View::Audio,
            View::Work,
            View::Rules(None),
            View::Rules(Some(file.clone())),
            View::Edit(file.clone()),
            View::Share(file),
        ] {
            assert_eq!(View::parse(view.arguments()).unwrap(), view);
        }
        assert_eq!(View::parse([]).unwrap(), View::Editor);
        assert!(View::parse(["edit".into()]).is_err());
        assert!(View::parse(["other".into()]).is_err());
        assert_eq!(View::of(CommandId::Edit, None), None);
        assert_eq!(View::of(CommandId::CaptureRegion, None), None);
    }

    #[test]
    fn questions_and_status_survive_the_line() {
        for q in [
            Question::Run(CommandId::CaptureText),
            Question::FixKeys(KeyFix::UseSpare),
        ] {
            let text = serde_json::to_string(&q).unwrap();
            assert!(!text.contains('\n'));
            assert_eq!(serde_json::from_str::<Question>(&text).unwrap(), q);
        }
        let old: Status = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Status::default());
    }
}
