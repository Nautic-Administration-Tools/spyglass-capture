//! Why a file did not go to the recycle bin.
use std::fmt;

/// The file is still in its place in every case.
#[derive(Debug)]
pub enum RecycleError {
    /// This file cannot go there: a network drive, a memory card, a full or switched off bin, or a
    /// system without one. The caller may ask the user whether to delete it for good instead.
    NotPossible(String),
    /// Something else went wrong, such as a file that is gone or in use. Deleting it for good is no
    /// answer to that.
    Failed(anyhow::Error),
}

/// One sentence with a full stop, ready to show.
impl fmt::Display for RecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPossible(why) => f.write_str(why),
            Self::Failed(error) => write!(f, "{error}."),
        }
    }
}

impl std::error::Error for RecycleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotPossible(_) => None,
            Self::Failed(error) => error.source(),
        }
    }
}
