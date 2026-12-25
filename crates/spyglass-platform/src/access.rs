//! Whether the system lets the program see the screen, and why a capture can stop.
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// Nothing to ask.
    #[default]
    Granted,
    /// The system may ask the user first, so a capture can take as long as the user likes. A backend
    /// is then never asked twice for one capture.
    AsksUser,
    /// The user must allow it in the settings of the system first.
    Missing,
    /// This system has no way to do it.
    Unavailable,
}

/// A backend returns this as its error when a capture stopped for a reason that is no failure:
/// `Err(CaptureStop::Cancelled.into())`. Any other error is a failure with a text for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureStop {
    /// The user closed the question of the system. Say nothing about it.
    Cancelled,
    /// The system or the user said no. Explain how to allow it.
    NotAllowed,
}

impl fmt::Display for CaptureStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "The capture was cancelled",
            Self::NotAllowed => "The system does not allow pictures of the screen",
        })
    }
}

impl std::error::Error for CaptureStop {}
