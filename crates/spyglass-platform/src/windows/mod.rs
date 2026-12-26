//! Windows backend, for Windows 10 1703 and later. One file per trait.
mod capture;
mod clipboard;
mod com;
mod dib;
pub(crate) mod explorer_menu;
mod hotkeys;
mod hurry;
mod keys;
mod lock;
mod messages;
mod ocr;
mod own_windows;
mod print_screen;
mod recycle_bin;
mod save_dialog;
mod secrets;
mod video_help;
pub(crate) mod watch;
mod window_list;
mod window_picture;
#[cfg(feature = "work")]
pub mod work;

pub use hurry::{hurry, Hurry};
pub use lock::screen_is_locked;
pub use messages::{open_folder, show_message};
pub use own_windows::{
    allow_foreground, keep_own_lines, make_tool_window, set_window_opacity, show_window,
    utc_offset_minutes, work_area,
};
pub use print_screen::{print_screen_opens_snipping_tool, set_print_screen_opens_snipping_tool};
pub use recycle_bin::move_to_recycle_bin;
pub use save_dialog::ask_save_path;
pub use video_help::{
    exclude_from_capture, open_file, red_strips, show_in_folder, video_recording_possible,
};
#[cfg(feature = "recording")]
pub mod recording;
#[cfg(feature = "sound")]
pub mod sound;

use crate::{
    Capabilities, Clipboard, Hotkeys, ScreenCapture, SecretStore, TextRecognition, WindowList,
};
use anyhow::{Context, Result};
use windows::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

pub fn capabilities() -> Capabilities {
    Capabilities {
        capture_screen: true,
        list_windows: true,
        global_hotkeys: true,
        text_recognition: true,
        save_dialog: true,
        window_help: true,
        stay_on_top: true,
        local_time: true,
        snipping_key: true,
        recycle_bin: true,
        record_video: video_recording_possible(),
    }
}

/// Makes the program see physical pixels on every monitor. Call it once, before any window exists.
/// Succeeds when the manifest or the GUI toolkit has already chosen the same mode.
pub fn enable_high_dpi() -> Result<()> {
    let wanted = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    // SAFETY: these calls take and return plain values.
    unsafe {
        match SetProcessDpiAwarenessContext(wanted) {
            Ok(()) => Ok(()),
            Err(_)
                if AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), wanted)
                    .as_bool() =>
            {
                Ok(())
            }
            Err(e) => Err(e).context("Could not turn on sharp display on scaled monitors"),
        }
    }
}

pub fn screen_capture() -> Box<dyn ScreenCapture> {
    Box::new(capture::GdiCapture)
}
pub fn window_list() -> Box<dyn WindowList> {
    Box::new(window_list::DesktopWindows)
}
pub fn clipboard() -> Box<dyn Clipboard> {
    Box::new(clipboard::SystemClipboard)
}
/// `waker` runs on the hotkey thread after each press, so the GUI can ask for a repaint and then
/// call `pressed()`. It must return quickly and must not wait for the thread that drops this value.
pub fn hotkeys(waker: impl Fn() + Send + 'static) -> Result<Box<dyn Hotkeys + Send>> {
    Ok(Box::new(hotkeys::HotkeyThread::start(waker)?))
}
pub fn text_recognition() -> Box<dyn TextRecognition> {
    Box::new(ocr::WindowsOcr)
}
pub fn secret_store() -> Box<dyn SecretStore> {
    Box::new(secrets::CredentialManager)
}

/// Text for a Windows call, with the closing zero.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Physical coordinates on this thread for as long as the value lives, whatever the program chose.
struct PhysicalPixels {
    previous: DPI_AWARENESS_CONTEXT,
    _this_thread: std::marker::PhantomData<*const ()>,
}

impl PhysicalPixels {
    fn enter() -> Self {
        // SAFETY: plain values; the change is limited to this thread and undone in `drop`.
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self {
            previous,
            _this_thread: std::marker::PhantomData,
        }
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.previous.0.is_null() {
            // SAFETY: restores the value that Windows returned for this same thread.
            unsafe { SetThreadDpiAwarenessContext(self.previous) };
        }
    }
}
