//! Stand-in for systems without a backend. It reports no capabilities and explains every refusal.
use crate::{
    Access, Capabilities, CaptureOptions, Clipboard, Frame, Hotkeys, Monitor, RecycleError,
    SaveRequest, ScreenCapture, SecretStore, TextRecognition, WindowInfo, WindowList,
};
use anyhow::{bail, Context, Result};
use spyglass_core::{Bitmap, Rect};
use std::path::PathBuf;

struct Unsupported;

fn unavailable<T>(feature: &str) -> Result<T> {
    bail!("{feature} is not available on this system yet")
}

pub fn capabilities() -> Capabilities {
    Capabilities::default()
}
/// Nothing to prepare on this system.
pub fn enable_high_dpi() -> Result<()> {
    Ok(())
}
pub fn screen_capture() -> Box<dyn ScreenCapture> {
    Box::new(Unsupported)
}
pub fn window_list() -> Box<dyn WindowList> {
    Box::new(Unsupported)
}
pub fn clipboard() -> Box<dyn Clipboard> {
    Box::new(Unsupported)
}
pub fn hotkeys(_waker: impl Fn() + Send + 'static) -> Result<Box<dyn Hotkeys + Send>> {
    Ok(Box::new(Unsupported))
}
pub fn text_recognition() -> Box<dyn TextRecognition> {
    Box::new(Unsupported)
}
pub fn secret_store() -> Box<dyn SecretStore> {
    Box::new(Unsupported)
}
pub fn make_tool_window(_window: isize, _takes_focus: bool) -> Result<()> {
    unavailable("This window style")
}
pub fn set_window_opacity(_window: isize, _opacity: f32) -> Result<()> {
    unavailable("Fading a window")
}
pub fn work_area(_area: Rect) -> Result<Rect> {
    unavailable("The work area")
}
/// Unknown on this system.
pub fn screen_is_locked() -> bool {
    false
}
/// Only for a program that has no window left to say it in.
pub fn show_message(title: &str, text: &str) {
    eprintln!("{title}. {text}");
}
pub fn video_recording_possible() -> bool {
    false
}
pub fn exclude_from_capture(_window: isize) -> Result<()> {
    bail!("Not available on this system")
}
pub fn red_strips(_strips: &[spyglass_core::Rect]) -> Result<Box<dyn std::any::Any>> {
    bail!("Not available on this system")
}
pub fn open_file(_file: &std::path::Path) -> Result<()> {
    bail!("Opening a file is not available on this system yet")
}
pub fn show_in_folder(file: &std::path::Path) -> Result<()> {
    open_folder(file.parent().unwrap_or(file))
}
pub fn open_folder(folder: &std::path::Path) -> Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(opener)
        .arg(folder)
        .spawn()
        .context("The folder could not be opened")?;
    // Somebody must hear that it ended, or it stays in the process list.
    std::thread::spawn(move || child.wait());
    Ok(())
}
/// Does nothing on this system.
pub struct Hurry;
pub fn hurry() -> Hurry {
    Hurry
}
pub fn show_window(_window: isize) -> Result<()> {
    unavailable("Showing a window without the keyboard")
}
pub fn allow_foreground(_process: u32) {}
pub fn ask_save_path(_request: &SaveRequest) -> Result<Option<PathBuf>> {
    unavailable("The file dialog")
}
/// Deletes nothing.
pub fn move_to_recycle_bin(_path: &std::path::Path) -> Result<(), RecycleError> {
    Err(RecycleError::NotPossible(
        "Moving files to the trash is not available on this system yet.".into(),
    ))
}
/// UTC until this system has its own backend.
pub fn utc_offset_minutes(_unix_ms: i64) -> i32 {
    0
}
pub fn print_screen_opens_snipping_tool() -> Result<bool> {
    unavailable("The Print Screen setting")
}
pub fn set_print_screen_opens_snipping_tool(_on: bool) -> Result<()> {
    unavailable("The Print Screen setting")
}

impl ScreenCapture for Unsupported {
    fn access(&self) -> Access {
        Access::Unavailable
    }
    fn monitors(&self) -> Result<Vec<Monitor>> {
        unavailable("Screen capture")
    }
    fn capture_desktop(&self, _options: CaptureOptions) -> Result<Frame> {
        unavailable("Screen capture")
    }
}

impl WindowList for Unsupported {
    fn windows(&self) -> Result<Vec<WindowInfo>> {
        unavailable("The window list")
    }
}

impl Clipboard for Unsupported {
    fn set_image(&self, _image: &Bitmap) -> Result<()> {
        unavailable("The clipboard")
    }
    fn set_text(&self, _text: &str) -> Result<()> {
        unavailable("The clipboard")
    }
    fn image(&self) -> Result<Option<Bitmap>> {
        unavailable("The clipboard")
    }
}

impl Hotkeys for Unsupported {
    fn register(&mut self, _id: u32, _keys: &str) -> Result<()> {
        unavailable("Keyboard shortcuts for the whole system")
    }
    fn unregister(&mut self, _id: u32) -> Result<()> {
        unavailable("Keyboard shortcuts for the whole system")
    }
    fn pressed(&mut self) -> Vec<u32> {
        Vec::new()
    }
}

impl TextRecognition for Unsupported {
    fn recognize(&self, _image: &Bitmap) -> Result<String> {
        unavailable("Text recognition")
    }
}

impl SecretStore for Unsupported {
    fn set(&self, _owner: &str, _field: &str, _secret: &str) -> Result<()> {
        unavailable("The password store")
    }
    fn get(&self, _owner: &str, _field: &str) -> Result<Option<String>> {
        unavailable("The password store")
    }
    fn delete(&self, _owner: &str, _field: &str) -> Result<()> {
        unavailable("The password store")
    }
}
