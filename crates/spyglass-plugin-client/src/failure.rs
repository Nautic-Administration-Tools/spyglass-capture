use crate::protocol::Reason;
use spyglass_core::registry::Problem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The user cancelled, or the job ran out of its own time.
    Stopped,
    /// Offer "Try again with more time": see `PluginEffect::with_time_limit`.
    TookTooLong,
    TooMuchMemory,
    Crashed,
    /// The file is not a module that Spyglass runs, for example because of a foreign import.
    Refused,
    NeedsNewer,
    /// `plugin.wasm` is missing, unreadable or not the file that was installed.
    Damaged,
    /// Three failures in a row. Offer "Turn off" and "Keep trying": see `LoadedPlugin::keep_trying`.
    Paused,
    ImageTooLarge,
    /// The worker did not start. This is not the fault of the plugin.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// For the log. It holds no paths, setting values or secrets.
    pub detail: String,
}

impl Failure {
    pub(crate) fn new(kind: FailureKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    pub(crate) fn from_worker(reason: Reason, detail: String) -> Self {
        let kind = match reason {
            Reason::Cancelled => FailureKind::Stopped,
            Reason::TimeLimit => FailureKind::TookTooLong,
            Reason::Memory => FailureKind::TooMuchMemory,
            Reason::Crashed => FailureKind::Crashed,
            Reason::Refused => FailureKind::Refused,
            Reason::NeedsNewer => FailureKind::NeedsNewer,
        };
        Self::new(kind, detail)
    }

    /// Counts towards the pause after three failures in a row.
    pub(crate) fn blames_plugin(&self) -> bool {
        use FailureKind::*;
        matches!(
            self.kind,
            TookTooLong | TooMuchMemory | Crashed | Refused | NeedsNewer
        )
    }

    /// `plugin` is the name that the user knows.
    pub fn problem(&self, plugin: &str) -> Problem {
        let safe = "Your capture is safe.";
        let message = match self.kind {
            FailureKind::Stopped => "The effect was stopped".into(),
            FailureKind::TookTooLong => format!("{plugin} took too long and was stopped. {safe}"),
            FailureKind::TooMuchMemory => {
                format!("{plugin} needed too much memory and was stopped. {safe}")
            }
            FailureKind::Crashed => format!("{plugin} could not finish. {safe}"),
            FailureKind::Refused => format!("{plugin} is not a plugin that Spyglass can run"),
            FailureKind::NeedsNewer => "This plugin needs a newer version of Spyglass".into(),
            FailureKind::Damaged => {
                format!("The files of {plugin} were changed or are missing. Add it again")
            }
            FailureKind::Paused => {
                format!("{plugin} is paused because it failed three times in a row. {safe}")
            }
            FailureKind::ImageTooLarge => "This image is too large for a plugin effect".into(),
            FailureKind::Unavailable => {
                format!("Spyglass could not start its plugin helper. {safe}")
            }
        };
        Problem::new(message, self.detail.clone())
    }
}
