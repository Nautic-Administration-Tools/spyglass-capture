//! One thing to do for one file, and how far it is.
use super::{Format, SpeechModel, TextLevel};
use crate::audio::AudioSource;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What should come out. More than one is allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Want {
    /// All words of a picture or PDF.
    Text,
    /// Category, application, title, description and tags.
    Describe,
    /// What is said in a sound or video file.
    Transcript,
}

/// Who asked. The order is the order of the work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Asked {
    #[default]
    User,
    Agent,
    /// A watched folder, or what happens with every new capture.
    Automatic,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub file: PathBuf,
    pub want: Vec<Want>,
    pub asked: Asked,
    /// `None`: as in the settings.
    pub speech_model: Option<SpeechModel>,
    pub language: Option<String>,
    /// How many people speak. `None`: Spyglass finds out.
    pub speakers: Option<u8>,
    pub text_level: Option<TextLevel>,
    /// Reads and describes with the online service. `None`: as in the settings.
    pub online: Option<bool>,
    /// Started by a setting, such as a transcript after each recording. The user waits for it, so it
    /// is no work for later, but nothing is sent on the way of work that is asked for by hand.
    pub by_itself: bool,
    /// Writes the result beside the original, for other programs.
    pub beside: Option<Format>,
    /// The folder with rules that this file belongs to.
    pub rules: Option<PathBuf>,
    /// Puts a file from outside in the history.
    pub in_history: bool,
    /// Gives the recording a name from what was said, with date and time.
    pub rename: bool,
    /// The files of the single sources and the names of the sources, for who said what.
    pub sources: Vec<(PathBuf, AudioSource)>,
    /// The program of the capture, when Spyglass saw it. No model has to guess it then.
    pub application: String,
    /// When the capture was made, in milliseconds since 1970, UTC. 0: the time of the file.
    pub time_ms: i64,
    /// The result to write to. `None`: the one that the file has, or a new one.
    pub result: Option<String>,
}

impl Work {
    /// Whether the user or an assistant asked for exactly this.
    pub fn by_hand(&self) -> bool {
        self.asked != Asked::Automatic && !self.by_itself
    }
}

/// Steps that are finished, so that a crash repeats none of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Done {
    /// The id of the saved result.
    pub result: Option<String>,
    pub files: bool,
    pub name: bool,
    /// The name that the file is getting, without extension. Noted before it is moved.
    pub naming: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub added_ms: i64,
    #[serde(flatten)]
    pub work: Work,
    pub done: Done,
    pub tries: u32,
    /// What went wrong: one sentence for the user.
    pub problem: Option<String>,
    pub ended_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Waiting,
    Running,
    Done,
    Failed,
}

/// What a job waits for, or what is being done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub job: String,
    pub file: PathBuf,
    /// For people: "Transcribing", "Reading page 3 of 12".
    pub doing: String,
    /// 0 to 1000 thousandths. `None`: it cannot be said.
    pub thousandths: Option<u16>,
    pub seconds_left: Option<u32>,
}

/// Something that is missing before work can be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "need")]
pub enum Need {
    /// Parts that the user has not agreed to yet, and their size. See `Part::agree`.
    Download {
        parts: Vec<super::Part>,
        bytes: u64,
    },
    Memory {
        needed_mb: u64,
        free_mb: u64,
    },
    Battery,
    /// A video is being recorded.
    Recording,
}

/// `status.json`: what the worker does now. Out of date when `beat_ms` is older than 10 seconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub beat_ms: i64,
    pub running: Option<Progress>,
    /// Why nothing runs although something waits.
    pub waiting_for: Option<Need>,
    /// The engine in memory and its size.
    pub loaded: Option<(String, u64)>,
    /// What is being downloaded: bytes so far of all bytes of the parts that the user agreed to.
    pub download: Option<(super::Part, u64, u64)>,
    /// Why the last download stopped: one sentence. What came in is kept.
    pub download_problem: Option<String>,
}
