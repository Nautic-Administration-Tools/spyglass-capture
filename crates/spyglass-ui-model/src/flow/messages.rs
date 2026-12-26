//! What the flow hears and what it asks for.
use super::{Frozen, SetupAction, VideoChoices};
use crate::{
    commands::CommandId,
    hooks::Capture,
    selection::{Choice, Mode},
};
use spyglass_core::{
    library::Saved,
    recording::{Report, Request},
    video::Camera,
    Rect,
};
use std::{path::PathBuf, sync::Arc};

/// What to record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoTarget {
    pub area: Rect,
    pub app: String,
    pub window_title: String,
}

/// The buttons of the recording bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Pause,
    Resume,
    Stop,
    /// Asks first.
    Discard,
    ReallyDiscard,
    KeepRecording,
}

/// Why there is no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCapture {
    /// One sentence without its full stop.
    Failed(String),
    /// By the user, in a window of the system.
    Cancelled,
    NotAllowed,
}

impl<T: Into<String>> From<T> for NoCapture {
    fn from(why: T) -> Self {
        Self::Failed(why.into())
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A command from a hotkey, menu, button or search.
    Run(CommandId),
    Frozen(Result<Arc<Frozen>, NoCapture>),
    /// The user picked something in a window of the system.
    Picked {
        mode: Mode,
        result: Result<Capture, NoCapture>,
    },
    Chosen(Choice),
    Cancelled,
    /// The chosen part is cut out of the frozen picture.
    Cut {
        mode: Mode,
        result: Result<Capture, String>,
    },
    Saved {
        id: u64,
        result: Result<Saved, String>,
    },
    Copied {
        id: u64,
        result: Result<(), String>,
    },
    TextRead {
        id: u64,
        result: Result<String, String>,
    },
    /// `Ok(None)`: the user closed the dialog.
    SavedAs {
        id: u64,
        result: Result<Option<PathBuf>, String>,
    },
    /// A capture with its pixels, ready for a pinned window.
    PinReady(Result<Capture, String>),
    PanelClosed,
    /// The countdown reached zero.
    CountedDown,
    Bar(BarAction),
    /// A control of the window before a video.
    Setup(SetupAction),
    /// The webcams that are plugged in, for that window.
    Cameras(Vec<Camera>),
    /// What the recorder program says.
    Recorder(Report),
    /// The recorder ended or stopped answering. `kept` is what could be saved of the video.
    RecorderLost {
        kept: Option<PathBuf>,
    },
    /// The screen was locked or the monitors changed.
    Interrupted,
    /// A file could not be opened or shown.
    FileProblem(String),
}

#[derive(Clone, Debug)]
pub enum Effect {
    /// `settle` waits until our own windows have left the screen.
    Freeze {
        settle: bool,
        include_cursor: bool,
    },
    /// As `Freeze`, but the user picks in a window of the system.
    Pick {
        id: u64,
        mode: Mode,
        settle: bool,
        include_cursor: bool,
    },
    ShowOverlay {
        frozen: Arc<Frozen>,
        mode: Mode,
    },
    SwitchMode(Mode),
    /// The shell shows it, with a way to cancel, and sends `CountedDown` or `Cancelled`.
    StartCountdown,
    StopCountdown,
    HideOverlay,
    Cut {
        id: u64,
        frozen: Arc<Frozen>,
        choice: Choice,
    },
    Save(Capture),
    CopyImage(Capture),
    CopyText {
        id: u64,
        text: String,
    },
    ReadText(Capture),
    SaveAs(Capture),
    /// Loads the pixels when they were freed.
    PreparePin(Capture),
    ShowPin(Capture),
    /// The shell starts the recorder during the countdown, so the recording begins at once when it
    /// sends `Record(Request::Go)`. `Record(Request::Discard)` calls it off.
    PrepareRecording(VideoTarget),
    /// Asks which webcams are there, without opening one, and sends `Cameras`.
    ListCameras,
    /// Keeps the choices in the settings, before the recording that follows uses them.
    RememberVideo(VideoChoices),
    Record(Request),
    PlayFile(PathBuf),
    ShowFile(PathBuf),
    CopyFile {
        id: u64,
        file: PathBuf,
    },
    /// The video is safe, so the program can end now.
    QuitNow,
}
