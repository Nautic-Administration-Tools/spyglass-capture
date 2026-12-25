//! What the user must know when the system limits Spyglass: one explanation and one next step. Both
//! programs show the same words.
use crate::hotkeys::KeyFix;
use serde::{Deserialize, Serialize};
use spyglass_platform::Names;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Advice {
    /// This system has no way to take pictures.
    NoCapture,
    /// The user must allow pictures of the screen first.
    AllowCapture,
    /// The system gives out the keys, and Spyglass has none for a region yet.
    ChooseKeys,
    /// Programs get no keys here, but the desktop can start a command with one.
    OwnShortcut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: &'static str,
    pub body: String,
    /// The button. Without one, the body says what to do.
    pub step: Option<(KeyFix, String)>,
}

impl Advice {
    /// Worth a message when Spyglass starts without a window. The others wait in the home window.
    pub fn is_urgent(self) -> bool {
        matches!(self, Self::AllowCapture | Self::ChooseKeys)
    }

    pub fn words(self, names: &Names) -> Words {
        let system = names.system;
        let (title, body, step) = match self {
            Self::NoCapture => (
                "Spyglass cannot take pictures here",
                "This system has no way to do it. You can still open, edit and share the pictures \
                 in your history."
                    .to_owned(),
                None,
            ),
            Self::AllowCapture => (
                "Allow Spyglass to see the screen",
                format!(
                    "{system} keeps the screen private until you allow it. Allow Spyglass Capture \
                     in the settings. If it still does not work, quit Spyglass and start it again."
                ),
                Some((KeyFix::AllowCapture, "Open the settings")),
            ),
            Self::ChooseKeys => (
                "Choose the capture keys",
                "Your system decides which keys Spyglass gets, and asks you once.".to_owned(),
                Some((KeyFix::ChooseInSystem, "Choose keys")),
            ),
            Self::OwnShortcut => (
                "Make your own capture key",
                "Programs cannot take keys on this system. Open its keyboard settings and add a \
                 shortcut with the command: spyglass capture.region"
                    .to_owned(),
                None,
            ),
        };
        let step = step.map(|(fix, label)| (fix, label.to_owned()));
        Words { title, body, step }
    }
}
