//! Where recorded sound comes from. The studio lets the user choose, the settings keep the choice,
//! and `spyglass-recorder` opens the sources.
use serde::{Deserialize, Serialize};

/// Any number of these can be recorded at the same time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum AudioSource {
    /// Everything the default speakers play. Follows the default when it changes.
    DefaultSpeakers,
    /// Follows the default when it changes.
    DefaultMicrophone,
    /// `id` is the one of the system. `name` is for people, also when the device is unplugged.
    Speakers {
        id: String,
        name: String,
    },
    Microphone {
        id: String,
        name: String,
    },
    /// Only what one program plays, with the programs it started. `program` is its file name, such
    /// as `ms-teams.exe`, because it may start later and has another number each time.
    App {
        program: String,
        name: String,
    },
}

impl AudioSource {
    pub fn is_microphone(&self) -> bool {
        matches!(self, Self::DefaultMicrophone | Self::Microphone { .. })
    }

    /// Everything a pair of speakers plays, so also what every app plays there.
    pub fn is_speakers(&self) -> bool {
        matches!(self, Self::DefaultSpeakers | Self::Speakers { .. })
    }

    pub fn label(&self) -> &str {
        match self {
            Self::DefaultSpeakers => "All sound of this computer",
            Self::DefaultMicrophone => "My microphone",
            Self::Speakers { name, .. }
            | Self::Microphone { name, .. }
            | Self::App { name, .. } => name,
        }
    }

    /// The same device or program. Its name may differ, for example after a driver update.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Speakers { id: a, .. }, Self::Speakers { id: b, .. })
            | (Self::Microphone { id: a, .. }, Self::Microphone { id: b, .. }) => a == b,
            (Self::App { program: a, .. }, Self::App { program: b, .. }) => {
                a.eq_ignore_ascii_case(b)
            }
            _ => self == other,
        }
    }
}

/// A source the system offers now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSource {
    pub source: AudioSource,
    /// An app that plays something now, or a device that is the default.
    pub active: bool,
}

/// What the user chose for audio recordings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// Empty until the user chose. Then a start by key opens the window first.
    pub sources: Vec<AudioSource>,
    /// Also keep each source in a file of its own.
    pub separate_files: bool,
    /// The user read that the others in a conversation must know about the recording.
    pub consent_read: bool,
}

/// An audio recording as every window shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioNow {
    /// The recorder said that it records.
    pub started: bool,
    pub paused: bool,
    /// Stop was asked, and the recorder completes the file.
    pub stopping: bool,
    pub ms: u64,
    pub sources: Vec<AudioSource>,
    /// Loudest sample of the last moment for each source, 0 to 100.
    pub levels: Vec<u8>,
    /// What is missing, such as an app that does not run yet.
    pub notice: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_survive_the_settings_file_and_are_known_by_id() {
        let headset = |name: &str| AudioSource::Microphone {
            id: "{0.0.1}".into(),
            name: name.into(),
        };
        let teams = |program: &str| AudioSource::App {
            program: program.into(),
            name: "Teams".into(),
        };
        let all = vec![
            AudioSource::DefaultSpeakers,
            headset("Headset"),
            teams("a.exe"),
        ];
        let text = serde_json::to_string(&all).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<AudioSource>>(&text).unwrap(),
            all
        );
        assert!(headset("Old name").is_same(&headset("New name")));
        assert!(teams("A.EXE").is_same(&teams("a.exe")));
        assert!(!AudioSource::DefaultSpeakers.is_same(&AudioSource::DefaultMicrophone));
    }
}
