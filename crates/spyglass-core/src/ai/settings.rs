//! The choices of the user.
use super::Format;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpeechModel {
    /// NVIDIA Parakeet TDT 0.6B v3. Finds the language itself.
    #[default]
    Parakeet,
    WhisperSmall,
    WhisperTurbo,
}

impl SpeechModel {
    pub const ALL: [Self; 3] = [Self::Parakeet, Self::WhisperSmall, Self::WhisperTurbo];

    pub fn label(self) -> &'static str {
        match self {
            Self::Parakeet => "Best for most (Parakeet v3)",
            Self::WhisperSmall => "Smallest (Whisper small)",
            Self::WhisperTurbo => "Most languages (Whisper large-v3-turbo)",
        }
    }
    /// Parakeet takes no language: it finds it itself.
    pub fn takes_language(self) -> bool {
        self != Self::Parakeet
    }
}

/// Code and name of the languages that are offered. An empty code means: find it.
pub const LANGUAGES: [(&str, &str); 7] = [
    ("", "Find the language"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextLevel {
    /// The recognition of Windows. About a second for a page.
    #[default]
    Quick,
    /// The vision model as well. Better headings and tables, much slower.
    Careful,
}

/// How much of the computer the work may take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    /// Only what nothing else needs: idle priority, efficiency mode, a quarter of the threads.
    Quiet,
    /// Below normal priority and half of the threads.
    #[default]
    Balanced,
    /// Normal priority and all threads but one.
    Full,
}

impl Speed {
    pub fn threads(self, of: usize) -> usize {
        match self {
            Self::Quiet => of / 4,
            Self::Balanced => of / 2,
            Self::Full => of.saturating_sub(1),
        }
        .clamp(1, 16)
    }
}

/// What AI assistants may do through `spyglass-ai mcp`. Everything is off until `on`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentRights {
    pub on: bool,
    /// Search the history, and see captures, text and transcripts.
    pub look: bool,
    /// Read, describe and transcribe files.
    pub work: bool,
    pub capture: bool,
    /// Tags, corrections, names, and deleting to the recycle bin.
    pub change: bool,
    /// Files outside the history that they may read.
    pub folders: Vec<PathBuf>,
}

impl Default for AgentRights {
    fn default() -> Self {
        Self {
            on: false,
            look: true,
            work: true,
            capture: false,
            change: false,
            folders: Vec::new(),
        }
    }
}

/// A service on the internet that reads pictures and pages instead of the model on this computer.
/// Sound is never sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnlineService {
    /// With the subscription of the user, through the Codex program where they signed in.
    ChatGpt,
    /// With a key of the Claude API. The rules of Anthropic do not let other programs use a
    /// subscription; that goes the other way round, by connecting Claude to Spyglass (`mcp`).
    Claude,
}

impl OnlineService {
    pub const ALL: [Self; 2] = [Self::ChatGpt, Self::Claude];

    pub fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Claude => "Claude",
        }
    }
}

/// Nothing is sent until the user chose a service and agreed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Online {
    /// Chosen in a window that says what is sent and to whom.
    pub service: Option<OnlineService>,
    /// Empty: the one that Spyglass recommends.
    pub model: String,
    /// For what is asked by hand, instead of the model on this computer.
    pub first: bool,
    /// Also for watched folders and new captures.
    pub automatic: bool,
}

/// What happens with each new picture by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewPictures {
    #[default]
    Nothing,
    Text,
    /// Text, description, category and tags.
    Everything,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub speech_model: SpeechModel,
    /// A code of `LANGUAGES`, for the models that take one.
    pub language: String,
    pub text_level: TextLevel,
    pub format: Format,
    /// For what the user asked for by hand.
    pub speed_asked: Speed,
    /// For watched folders and what happens by itself.
    pub speed_automatic: Speed,
    /// 0 to 30. An engine that waits holds gigabytes.
    pub keep_loaded_minutes: u8,
    pub pause_on_battery: bool,
    pub pause_while_recording: bool,
    /// Off keeps the vision model on the processor, for a graphics card that gives trouble.
    pub use_graphics_card: bool,
    pub transcribe_audio: bool,
    pub transcribe_video: bool,
    /// A transcript says who speaks.
    pub tell_speakers: bool,
    /// Voices that got a name are known again. Off: none is compared or added.
    pub remember_voices: bool,
    /// Recordings with a transcript get a name from what was said.
    pub name_recordings: bool,
    /// Transcripts are also saved here. `None`: only in Spyglass.
    pub transcript_folder: Option<PathBuf>,
    pub new_pictures: NewPictures,
    /// Code of the language for descriptions and tags. Empty: the one of the picture.
    pub describe_in: String,
    pub categories: Vec<String>,
    pub explorer_menu: bool,
    /// Folders with rules whose new files are converted by themselves.
    pub watched: Vec<PathBuf>,
    pub agents: AgentRights,
    pub online: Online,
}

impl Default for AiSettings {
    fn default() -> Self {
        let categories = [
            "Document", "Invoice", "Web page", "Message", "Code", "Error", "Settings", "Table",
            "Chart", "Map", "Photo", "Drawing", "Other",
        ];
        Self {
            speech_model: SpeechModel::default(),
            language: String::new(),
            text_level: TextLevel::default(),
            format: Format::default(),
            speed_asked: Speed::Balanced,
            speed_automatic: Speed::Quiet,
            keep_loaded_minutes: 0,
            pause_on_battery: true,
            pause_while_recording: true,
            use_graphics_card: true,
            transcribe_audio: false,
            transcribe_video: false,
            tell_speakers: true,
            remember_voices: true,
            name_recordings: true,
            transcript_folder: None,
            new_pictures: NewPictures::default(),
            describe_in: String::new(),
            categories: categories.map(String::from).to_vec(),
            explorer_menu: false,
            watched: Vec::new(),
            agents: AgentRights::default(),
            online: Online::default(),
        }
    }
}

impl AiSettings {
    /// The service for a job, or `None` for the model on this computer. `wish` is what the user
    /// chose for this one job. Work that starts by itself goes online only as long as the switch for
    /// it is on, whatever was so when the job was made.
    pub fn online_for(&self, by_hand: bool, wish: Option<bool>) -> Option<OnlineService> {
        let online = match by_hand {
            true => wish.unwrap_or(self.online.first),
            false => self.online.automatic && wish != Some(false),
        };
        self.online.service.filter(|_| online)
    }

    pub fn keep_in_range(&mut self) {
        self.keep_loaded_minutes = self.keep_loaded_minutes.min(30);
        if !LANGUAGES.iter().any(|(code, _)| *code == self.language) {
            self.language.clear();
        }
        self.categories.retain(|c| !c.trim().is_empty());
        if self.categories.is_empty() {
            self.categories = Self::default().categories;
        }
    }
}
