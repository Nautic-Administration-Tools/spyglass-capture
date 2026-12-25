//! For moments without a window of our own: a last message, and a folder in Explorer.
use super::wide;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
};

/// Waits until the user closes it. Use it only when the program must end or could not start,
/// because it keeps memory that a resident program should not hold.
pub fn show_message(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    let look = MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND;
    // SAFETY: both texts end with a zero and live during the call.
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), look);
    }
}

pub fn open_folder(folder: &Path) -> Result<()> {
    // The full path, so that no other explorer.exe can answer.
    let windows =
        std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    std::process::Command::new(windows.join("explorer.exe"))
        .arg(folder)
        .spawn()
        .context("The folder could not be opened")?;
    Ok(())
}
