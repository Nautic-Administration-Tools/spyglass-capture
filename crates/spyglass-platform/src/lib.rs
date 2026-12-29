//! The only crate that calls the operating system. Each backend reports what it can do.
use anyhow::Result;
use spyglass_core::{Bitmap, Rect};
use std::path::PathBuf;

mod access;
pub mod explorer_menu;
mod names;
#[cfg(feature = "recording")]
pub mod recording;
mod recycle;
#[cfg(feature = "sound")]
pub mod sound;
mod startup;
pub mod watch;
pub mod work;
#[cfg(all(windows, feature = "recording"))]
pub use windows::recording::{
    cameras, open_camera, prepare_recording, probe, CardFilm, ScreenPictures, Shape, SystemClock,
    SystemSound, Writer,
};
#[cfg(all(windows, feature = "bench"))]
pub use windows::recording::{made_up_film, made_up_pictures, page, usage};
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use crate::unsupported as system;
#[cfg(windows)]
use crate::windows as system;

pub use access::{Access, CaptureStop};
pub use names::{Names, NAMES};
pub use recycle::RecycleError;
pub use startup::{sign_in_start, started_at_sign_in, SignInStart};
/// `move_to_recycle_bin` never deletes a file for good. It may take a while, so call it on a job.
pub use system::{
    allow_foreground, ask_save_path, capabilities, clipboard, enable_high_dpi,
    exclude_from_capture, hotkeys, hurry, make_tool_window, move_to_recycle_bin, open_file,
    open_folder, print_screen_opens_snipping_tool, red_strips, screen_capture, screen_is_locked,
    secret_store, set_print_screen_opens_snipping_tool, set_window_opacity, show_in_folder,
    show_message, show_window, text_recognition, utc_offset_minutes, video_recording_possible,
    window_list, work_area, Hurry,
};

/// For `allow_foreground`: whichever program is next.
pub const ANY_PROGRAM: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub capture_screen: bool,
    pub list_windows: bool,
    pub global_hotkeys: bool,
    pub text_recognition: bool,
    pub save_dialog: bool,
    /// `make_tool_window`, `set_window_opacity`, `show_window` and `work_area` work.
    pub window_help: bool,
    /// A window can stay above all others.
    pub stay_on_top: bool,
    /// `utc_offset_minutes` knows the local time.
    pub local_time: bool,
    /// The system can give Print Screen to a tool of its own, and we can change that.
    pub snipping_key: bool,
    pub recycle_bin: bool,
    /// The system can record the screen. The recorder program must be there as well.
    pub record_video: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: String,
    /// Physical pixels in the virtual desktop. A system that counts in points, such as macOS, has no
    /// such desktop: its backend lays the monitors out side by side without overlap, and `Frame`
    /// uses the same layout.
    pub area: Rect,
    pub scale: f32,
    pub primary: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub app: String,
    /// The visible frame, without the invisible resize border.
    pub area: Rect,
    /// Another window lies over a part of it, so the screen does not show all of it.
    pub covered: bool,
    /// Radius of the round corners in pixels. 0 for square ones.
    pub corner: u32,
}

/// One frozen picture of the whole virtual desktop. `area` gives its origin.
#[derive(Clone, Debug)]
pub struct Frame {
    pub image: Bitmap,
    pub area: Rect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureOptions {
    pub include_cursor: bool,
}

/// What the file dialog for "Save as" starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveRequest {
    pub title: String,
    /// The first time. Later the system starts where the user saved before.
    pub folder: PathBuf,
    /// File name without extension.
    pub name: String,
    /// Label and extension of every file type.
    pub kinds: Vec<(String, String)>,
    /// Index of the type to start with.
    pub kind: usize,
}

/// All calls run on a background thread, except `access`, `only_picks`, `is_locked` and `monitors`. They may block
/// for seconds or minutes when the system asks the user. An asynchronous API waits inside the call.
pub trait ScreenCapture: Send + Sync {
    /// Quick, and never asks the user anything.
    fn access(&self) -> Access {
        Access::Granted
    }
    /// Shows the question or the settings page of the system. Returns before the user is done.
    fn request_access(&self) -> Result<()> {
        anyhow::bail!("Allow it in the settings of your system")
    }
    /// The program never gets the whole desktop, only what the user picks in a window of the system.
    fn only_picks(&self) -> bool {
        false
    }
    /// Lets the user pick in a window of the system. May return `CaptureStop` as its error.
    fn pick(&self, _options: CaptureOptions) -> Result<Bitmap> {
        anyhow::bail!("This system has no window to pick a part of the screen")
    }
    /// The user sees the sign-in screen or a permission prompt instead of the desktop. Quick.
    fn is_locked(&self) -> bool {
        false
    }
    fn monitors(&self) -> Result<Vec<Monitor>>;
    /// May return `CaptureStop` as its error.
    fn capture_desktop(&self, options: CaptureOptions) -> Result<Frame>;
}

pub trait WindowList: Send + Sync {
    /// Visible top-level windows, front to back, without our own process.
    fn windows(&self) -> Result<Vec<WindowInfo>>;
    /// What the window itself shows now, also where others cover it. As large as its `area`,
    /// or smaller when the system enlarges the window of an old program on a scaled monitor.
    /// Fails when the window is gone, does not answer or gives an empty picture.
    fn picture(&self, _window: u64) -> Result<Bitmap> {
        anyhow::bail!("Pictures of covered windows are not available on this system")
    }
}

pub trait Clipboard: Send + Sync {
    fn set_image(&self, image: &Bitmap) -> Result<()>;
    fn set_text(&self, text: &str) -> Result<()>;
    fn image(&self) -> Result<Option<Bitmap>>;
    /// Puts a file on the clipboard, so it can be pasted into a folder or a message.
    fn set_file(&self, _file: &std::path::Path) -> Result<()> {
        anyhow::bail!("Copying a file is not available on this system")
    }
}

/// One action for a system that gives out the keys itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub id: u32,
    /// Stable name, by which the system remembers the user's choice.
    pub name: String,
    /// What the user reads in the dialog of the system.
    pub label: String,
    /// Only a suggestion.
    pub keys: Option<String>,
}

/// Key names such as "PrintScreen", "Ctrl+Shift+4".
///
/// Two kinds of system: normally the program takes keys with `register`. When `system_decides`, it
/// only calls `offer` once, and hears from `assigned` what the user chose.
pub trait Hotkeys {
    fn system_decides(&self) -> bool {
        false
    }
    /// Offers all actions at once. Returns at once, although the system may ask the user. Runs the
    /// waker when `assigned` has news.
    fn offer(&mut self, _shortcuts: &[Shortcut]) -> Result<()> {
        anyhow::bail!("This system does not give out keys")
    }
    /// All ids that have a key now, with the text of the key in the words of the system. `None`
    /// when nothing changed since the last call. Never blocks.
    fn assigned(&mut self) -> Option<Vec<(u32, String)>> {
        None
    }
    /// Opens the dialog of the system in which the user changes the keys.
    fn choose_in_system(&mut self) -> Result<()> {
        anyhow::bail!("Change the keys in the settings of your system")
    }
    /// The error says that another program holds the key.
    fn register(&mut self, id: u32, keys: &str) -> Result<()>;
    fn unregister(&mut self, id: u32) -> Result<()>;
    /// Ids pressed since the last call. Never blocks.
    fn pressed(&mut self) -> Vec<u32>;
}

/// A recognised word and where it is, in pixels of the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub trait TextRecognition: Send + Sync {
    fn recognize(&self, image: &Bitmap) -> Result<String>;

    /// The words of each line that was found. Reading order between lines is not promised.
    fn lines(&self, _image: &Bitmap) -> Result<Vec<Vec<Word>>> {
        anyhow::bail!("Text with its place cannot be read on this computer")
    }

    /// As `lines`, but quicker: small letters can be missed.
    fn glance(&self, image: &Bitmap) -> Result<Vec<Vec<Word>>> {
        self.lines(image)
    }

    /// What `lines` gives, for a picture that `glance` has seen.
    fn after_glance(&self, _image: &Bitmap, seen: Vec<Vec<Word>>) -> Result<Vec<Vec<Word>>> {
        Ok(seen)
    }
}

pub trait SecretStore: Send + Sync {
    fn set(&self, owner: &str, field: &str, secret: &str) -> Result<()>;
    fn get(&self, owner: &str, field: &str) -> Result<Option<String>>;
    fn delete(&self, owner: &str, field: &str) -> Result<()>;
}
