//! What the resident needs from the operating system. Tests and the demo use `fakes::services`.
use anyhow::Result;
use spyglass_core::Rect;
use spyglass_platform::{
    Clipboard, Hotkeys, Monitor, SaveRequest, ScreenCapture, TextRecognition, WindowList,
};
use std::{path::PathBuf, sync::Arc};

/// Runs on any thread to make the main thread look for news.
pub type Wake = Arc<dyn Fn() + Send + Sync>;
/// Starts the hotkeys. The app gives the waker, so it calls this after the window system runs.
pub type HotkeyStart = Box<dyn FnOnce(Wake) -> Result<Box<dyn Hotkeys>>>;

/// Asks the user for a file name. `None` when the user closed the dialog. Blocks until then.
pub type AskSavePath = Arc<dyn Fn(&SaveRequest) -> Result<Option<PathBuf>> + Send + Sync>;

/// Window behaviour that the window toolkit cannot set. `window` is the raw handle: an `HWND`
/// on Windows. A backend for another system decides what it is, and `Screen::handle` gives it.
pub trait NativeWindows: Send + Sync {
    /// Call it before and after showing, because the toolkit resets the style.
    /// Hides one of our windows from the taskbar and from Alt+Tab. When `takes_focus` is false,
    /// a click must not give it the keyboard either.
    fn make_tool_window(&self, window: isize, takes_focus: bool) -> Result<()>;
    /// 1 is solid and 0 is invisible.
    fn set_opacity(&self, window: isize, opacity: f32) -> Result<()>;
    /// Shows one of our windows above all others at once, without animation and without giving it the
    /// keyboard. Activating a window can take much longer than showing it.
    fn show(&self, _window: isize) -> Result<()> {
        anyhow::bail!("Not available on this system")
    }
    /// Whether a window really stays above all others.
    fn stays_on_top(&self) -> bool {
        true
    }
    /// Leaves one of our windows out of screen captures.
    fn exclude_from_capture(&self, _window: isize) -> Result<()> {
        anyhow::bail!("Not available on this system")
    }
    /// The frame around a recorded area, as strips that are never captured. Dropping the result
    /// removes them.
    fn red_strips(&self, _strips: &[Rect]) -> Result<Box<dyn std::any::Any>> {
        anyhow::bail!("Not available on this system")
    }
    /// The part of a monitor that the taskbar leaves free.
    fn work_area(&self, monitor: &Monitor) -> Result<Rect>;
}

/// Asks and changes whether Windows opens Snipping Tool with Print Screen.
#[derive(Clone, Copy)]
pub struct SnippingKey {
    pub is_on: fn() -> Result<bool>,
    /// Only after the user chose it: this changes a Windows setting.
    pub turn_off: fn() -> Result<()>,
}

pub struct Services {
    pub capture: Arc<dyn ScreenCapture>,
    pub windows: Option<Arc<dyn WindowList>>,
    pub clipboard: Arc<dyn Clipboard>,
    pub text: Option<Arc<dyn TextRecognition>>,
    pub hotkeys: Option<HotkeyStart>,
    /// `None` where the system offers no such help.
    pub native: Option<Arc<dyn NativeWindows>>,
    pub snipping_key: Option<SnippingKey>,
    pub save_dialog: Option<AskSavePath>,
    /// Minutes between UTC and the local time at this moment (milliseconds since 1970), for file
    /// names. Without it names use UTC.
    pub utc_offset_minutes: Option<fn(i64) -> i32>,
}
