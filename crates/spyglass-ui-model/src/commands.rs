//! The one list of user actions. Tray, home window, overlay, panel, hotkeys and search read it.
use crate::icons::Icon;
use serde::{Deserialize, Serialize};
use spyglass_core::keyboard::Keyboard;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CommandId {
    CaptureRegion,
    CaptureWindow,
    CaptureFullScreen,
    CaptureText,
    CaptureLastRegion,
    CaptureAllScreens,
    CaptureDelayed,
    CaptureVideo,
    /// Opens the window with the sources, also to follow a recording that runs.
    RecordAudio,
    /// Starts with the sources of last time, or stops the audio recording.
    ToggleAudio,
    StopRecording,
    StopAudio,
    PauseAudio,
    ResumeAudio,
    Copy,
    Edit,
    SaveAs,
    Share,
    Pin,
    Play,
    ShowInFolder,
    ShowPanel,
    OpenHome,
    OpenEditor,
    OpenHistory,
    OpenSettings,
    OpenWork,
    OpenRules,
    OpenHelp,
    OpenLogFolder,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Capture,
    /// Actions on a finished capture, shown in the next-step panel.
    Result,
    /// Actions on a finished video. Only its panel offers them.
    Video,
    App,
    /// For reporting a problem. In the tray and in search, but not among the daily actions.
    Help,
}

/// What must exist before a command is offered. A command without it is hidden, never dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Nothing,
    ScreenCapture,
    /// The whole desktop, not only what the user picks in a window of the system.
    WholeDesktop,
    WindowList,
    TextRecognition,
    Editor,
    SaveAs,
    Share,
    History,
    Settings,
    /// A window that stays above all others.
    OnTop,
    /// The system and the recorder program can record videos.
    Recorder,
    /// A recording runs now.
    WhileRecording,
    /// The recorder program can record sound.
    AudioRecorder,
    /// An audio recording runs now.
    WhileAudio,
    /// A finished video. Never met here: only the panel of the video offers such a command.
    FinishedVideo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Available {
    pub screen_capture: bool,
    pub window_list: bool,
    pub text_recognition: bool,
    pub editor: bool,
    pub save_as: bool,
    pub share: bool,
    pub history: bool,
    pub settings: bool,
    /// A limit of the system: the user picks in a window of the system, so there is no overlay.
    pub only_picks: bool,
    /// A limit of the system: no window can stay above all others.
    pub never_on_top: bool,
    pub record_video: bool,
    pub recording_now: bool,
    pub record_audio: bool,
    /// An audio recording runs. It can run beside captures and videos.
    pub audio_now: bool,
}

impl Available {
    pub const ALL: Self = Self {
        screen_capture: true,
        window_list: true,
        text_recognition: true,
        editor: true,
        save_as: true,
        share: true,
        history: true,
        settings: true,
        only_picks: false,
        never_on_top: false,
        record_video: true,
        recording_now: false,
        record_audio: true,
        audio_now: false,
    };

    pub fn has(&self, need: Need) -> bool {
        match need {
            Need::Nothing => true,
            Need::ScreenCapture => self.screen_capture,
            Need::WholeDesktop => self.screen_capture && !self.only_picks,
            Need::WindowList => self.screen_capture && self.window_list && !self.only_picks,
            Need::TextRecognition => self.screen_capture && self.text_recognition,
            Need::Editor => self.editor,
            Need::SaveAs => self.save_as,
            Need::Share => self.share,
            Need::History => self.history,
            Need::Settings => self.settings,
            Need::OnTop => !self.never_on_top,
            Need::Recorder => self.screen_capture && self.record_video && !self.only_picks,
            Need::WhileRecording => self.recording_now,
            Need::AudioRecorder => self.record_audio,
            Need::WhileAudio => self.audio_now,
            Need::FinishedVideo => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    /// Stable name for settings files and the command line.
    pub name: &'static str,
    /// Named by its result.
    pub label: &'static str,
    /// For tight places such as the overlay bar.
    pub short: &'static str,
    pub icon: Icon,
    pub group: Group,
    pub need: Need,
    /// Single key inside the overlay or the panel.
    pub local_key: Option<char>,
    /// Everyday words that find this command.
    pub synonyms: &'static [&'static str],
}

macro_rules! command {
    ($id:ident, $name:literal, $label:literal, $short:literal, $group:ident, $need:ident,
     $local:expr, [$($word:literal),* $(,)?]) => {
        command!($id = $id, $name, $label, $short, $group, $need, $local, [$($word),*])
    };
    ($id:ident = $icon:ident, $name:literal, $label:literal, $short:literal, $group:ident,
     $need:ident, $local:expr, [$($word:literal),* $(,)?]) => {
        Command {
            id: CommandId::$id,
            name: $name,
            label: $label,
            short: $short,
            icon: Icon::$icon,
            group: Group::$group,
            need: Need::$need,
            local_key: $local,
            synonyms: &[$($word),*],
        }
    };
}

pub static COMMANDS: &[Command] = &[
    command!(
        CaptureRegion,
        "capture.region",
        "Capture an area",
        "Area",
        Capture,
        ScreenCapture,
        Some('R'),
        [
            "screenshot",
            "snip",
            "region",
            "part",
            "crop",
            "selection",
            "print screen",
            "grab"
        ]
    ),
    command!(
        CaptureWindow,
        "capture.window",
        "Capture a window",
        "Window",
        Capture,
        WindowList,
        Some('W'),
        ["screenshot", "app", "program", "dialog"]
    ),
    command!(
        CaptureFullScreen,
        "capture.full-screen",
        "Capture the full screen",
        "Full screen",
        Capture,
        WholeDesktop,
        Some('F'),
        [
            "screenshot",
            "monitor",
            "display",
            "desktop",
            "everything",
            "whole"
        ]
    ),
    command!(
        CaptureText,
        "capture.text",
        "Copy text from screen",
        "Copy text",
        Capture,
        TextRecognition,
        Some('T'),
        [
            "ocr",
            "read",
            "recognize",
            "recognise",
            "words",
            "extract",
            "scan"
        ]
    ),
    command!(
        CaptureLastRegion,
        "capture.last-region",
        "Capture the last area again",
        "Last area",
        Capture,
        WholeDesktop,
        Some('L'),
        ["repeat", "same", "previous", "region", "screenshot"]
    ),
    command!(
        CaptureAllScreens,
        "capture.all-screens",
        "Capture all screens",
        "All screens",
        Capture,
        WholeDesktop,
        Some('A'),
        [
            "screenshot",
            "monitors",
            "displays",
            "desktop",
            "everything"
        ]
    ),
    command!(
        CaptureDelayed,
        "capture.delayed",
        "Capture after a delay",
        "Delay",
        Capture,
        ScreenCapture,
        Some('D'),
        [
            "timer",
            "countdown",
            "wait",
            "menu",
            "later",
            "seconds",
            "screenshot"
        ]
    ),
    command!(
        CaptureVideo,
        "capture.video",
        "Record a video",
        "Video",
        Capture,
        Recorder,
        Some('V'),
        ["record", "movie", "mp4", "screen recording", "film"]
    ),
    command!(
        RecordAudio,
        "capture.audio",
        "Record audio",
        "Audio",
        Capture,
        AudioRecorder,
        None,
        [
            "sound",
            "microphone",
            "voice",
            "teams",
            "meeting",
            "call",
            "m4a",
            "speakers"
        ]
    ),
    command!(
        ToggleAudio = RecordAudio,
        "audio.toggle",
        "Start or stop audio at once",
        "Audio at once",
        App,
        AudioRecorder,
        None,
        [
            "record",
            "sound",
            "microphone",
            "teams",
            "meeting",
            "last sources"
        ]
    ),
    command!(
        StopAudio = StopRecording,
        "audio.stop",
        "Stop the audio recording",
        "Stop",
        App,
        WhileAudio,
        None,
        ["finish", "end", "sound", "meeting"]
    ),
    command!(
        PauseAudio = PauseRecording,
        "audio.pause",
        "Pause the audio recording",
        "Pause",
        App,
        WhileAudio,
        None,
        ["hold", "break", "sound", "meeting"]
    ),
    command!(
        ResumeAudio = Play,
        "audio.resume",
        "Resume the audio recording",
        "Resume",
        App,
        WhileAudio,
        None,
        ["continue", "go on", "sound", "meeting"]
    ),
    command!(
        StopRecording,
        "recording.stop",
        "Stop recording",
        "Stop",
        App,
        WhileRecording,
        None,
        ["video", "finish", "end"]
    ),
    command!(
        Play,
        "video.play",
        "Play",
        "Play",
        Video,
        FinishedVideo,
        None,
        ["watch", "view"]
    ),
    command!(
        ShowInFolder,
        "video.folder",
        "Show in folder",
        "Show in folder",
        Video,
        FinishedVideo,
        None,
        ["explorer", "find the file", "location"]
    ),
    command!(
        Copy,
        "result.copy",
        "Copy",
        "Copy",
        Result,
        Nothing,
        None,
        ["clipboard", "paste"]
    ),
    command!(
        Edit,
        "result.edit",
        "Edit",
        "Edit",
        Result,
        Editor,
        None,
        ["draw", "arrow", "annotate", "mark", "blur", "hide", "crop"]
    ),
    command!(
        SaveAs,
        "result.save-as",
        "Save as",
        "Save as",
        Result,
        SaveAs,
        None,
        ["file", "folder", "export", "png", "jpg", "store"]
    ),
    command!(
        Share,
        "result.share",
        "Share",
        "Share",
        Result,
        Share,
        None,
        ["send", "upload", "link", "mail", "publish"]
    ),
    command!(
        Pin,
        "result.pin",
        "Pin",
        "Pin",
        Result,
        OnTop,
        None,
        ["stick", "on top", "float", "keep visible"]
    ),
    command!(
        ShowPanel,
        "app.last-capture",
        "Show the last capture",
        "Last capture",
        App,
        Nothing,
        None,
        ["panel", "again", "reopen", "previous", "recent"]
    ),
    command!(
        OpenEditor,
        "app.editor",
        "Open the editor",
        "Editor",
        App,
        Editor,
        None,
        ["library", "browse", "draw", "annotate", "edit", "picture", "image"]
    ),
    command!(
        OpenHistory,
        "app.history",
        "Open the history",
        "History",
        App,
        History,
        None,
        ["library", "old", "earlier", "captures", "find"]
    ),
    command!(
        OpenSettings,
        "app.settings",
        "Open the settings",
        "Settings",
        App,
        Settings,
        None,
        [
            "options",
            "preferences",
            "configure",
            "keys",
            "theme",
            "plugin",
            "sxcu",
            "destination"
        ]
    ),
    command!(
        OpenWork = Working,
        "app.work",
        "Open background work",
        "Background work",
        App,
        Settings,
        None,
        [
            "progress",
            "queue",
            "waiting",
            "transcribing",
            "failed",
            "download",
            "pause"
        ]
    ),
    command!(
        OpenRules = Folder,
        "app.rules",
        "Open folder rules",
        "Folder rules",
        App,
        Settings,
        None,
        [
            "watch",
            "convert",
            "recipe",
            "invoice",
            "automatic",
            "folder"
        ]
    ),
    command!(
        OpenHome,
        "app.home",
        "Open Spyglass Capture",
        "Home",
        App,
        Nothing,
        None,
        ["window", "start", "main"]
    ),
    Command {
        id: CommandId::OpenHelp,
        name: "app.help",
        label: "Help",
        short: "Help",
        icon: Icon::Help,
        group: Group::Help,
        need: Need::Nothing,
        local_key: None,
        synonyms: &["manual", "guide", "how", "documentation", "explain"],
    },
    Command {
        id: CommandId::OpenLogFolder,
        name: "app.log-folder",
        label: "Open log folder",
        short: "Log",
        icon: Icon::Folder,
        group: Group::Help,
        need: Need::Nothing,
        local_key: None,
        synonyms: &["problem", "error", "report", "support", "crash", "bug"],
    },
    command!(
        Quit,
        "app.quit",
        "Quit Spyglass Capture",
        "Quit",
        App,
        Nothing,
        None,
        ["exit", "close", "stop"]
    ),
];

pub fn get(id: CommandId) -> &'static Command {
    COMMANDS
        .iter()
        .find(|c| c.id == id)
        .expect("every id is in the list")
}

pub fn by_name(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

pub fn in_group(group: Group, available: Available) -> impl Iterator<Item = &'static Command> {
    COMMANDS
        .iter()
        .filter(move |c| c.group == group && available.has(c.need))
}

/// "PrintScreen" as people know it on their keyboard: "Print Screen".
pub fn key_text(keys: &str) -> String {
    Keyboard::HERE.text(keys)
}

/// Every word must match the label or a synonym. Label matches come first.
pub fn search(query: &str, available: Available) -> Vec<&'static Command> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(usize, &Command)> = COMMANDS
        .iter()
        .filter(|c| available.has(c.need))
        .filter_map(|c| {
            let label = c.label.to_lowercase();
            let mut score = 0;
            for word in &words {
                if label.split(' ').any(|part| part.starts_with(word.as_str())) {
                    continue;
                }
                let synonym = c.synonyms.iter().any(|s| s.contains(word.as_str()));
                if !synonym && !label.contains(word.as_str()) {
                    return None;
                }
                score += 1;
            }
            Some((score, c))
        })
        .collect();
    found.sort_by_key(|(score, _)| *score);
    found.into_iter().map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn ids_names_keys_and_icons_are_unique() {
        let names: BTreeSet<_> = COMMANDS.iter().map(|c| c.name).collect();
        let ids: BTreeSet<_> = COMMANDS.iter().map(|c| c.id).collect();
        assert_eq!((names.len(), ids.len()), (COMMANDS.len(), COMMANDS.len()));
        let local: Vec<_> = COMMANDS.iter().filter_map(|c| c.local_key).collect();
        assert_eq!(local.iter().collect::<BTreeSet<_>>().len(), local.len());
    }

    #[test]
    fn everyday_words_find_commands() {
        let first = |q: &str| search(q, Available::ALL).first().map(|c| c.id);
        assert_eq!(first("ocr"), Some(CommandId::CaptureText));
        assert_eq!(first("snip"), Some(CommandId::CaptureRegion));
        assert_eq!(first("region"), Some(CommandId::CaptureRegion));
        for word in ["plugin", "sxcu", "destination"] {
            assert_eq!(first(word), Some(CommandId::OpenSettings), "{word}");
        }
        assert_eq!(first("preferences"), Some(CommandId::OpenSettings));
        assert_eq!(first("Capture Window"), Some(CommandId::CaptureWindow));
        assert_eq!(first("exit"), Some(CommandId::Quit));
        assert!(search("  ", Available::ALL).is_empty());
        assert!(search("zebra", Available::ALL).is_empty());
    }

    #[test]
    fn commands_without_their_part_are_hidden() {
        let none = Available {
            screen_capture: true,
            ..Available::default()
        };
        assert!(search("settings", none).is_empty());
        let shown: Vec<_> = in_group(Group::Result, none).map(|c| c.id).collect();
        assert_eq!(shown, [CommandId::Copy, CommandId::Pin]);
        assert_eq!(in_group(Group::Capture, none).count(), 5);
    }
}
