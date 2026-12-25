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
use spyglass_core::audio::AudioNow;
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
    /// Choose the sources of an audio recording, start it and follow it.
    Audio,
    Edit(PathBuf),
    Share(PathBuf),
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
            Self::Audio => vec!["audio".into()],
            Self::Edit(file) => vec!["edit".into(), file.into()],
            Self::Share(file) => vec!["share".into(), file.into()],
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
            Some("audio") => Ok(Self::Audio),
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

pub fn ask_resident(folder: &Path, question: &Question) -> Result<Status> {
    let answer = link::ask(folder, RESIDENT, &serde_json::to_string(question)?)?;
    Ok(serde_json::from_str(&answer)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_survive_the_command_line() {
        let file = PathBuf::from("captures/Berth 9 – été.png");
        for view in [
            View::Home,
            View::Editor,
            View::Settings,
            View::Audio,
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
