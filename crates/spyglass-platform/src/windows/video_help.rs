//! Small things around videos that the resident needs: whether this Windows can record, windows
//! that stay out of recordings, and opening a finished file.
use anyhow::{bail, Context, Result};
use spyglass_core::Rect;
use std::{any::Any, os::windows::ffi::OsStrExt, path::Path, path::PathBuf};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CreateSolidBrush, UpdateWindow},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW,
                SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
                WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

fn system_folder() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from)
}

/// Looks only at files, so asking loads nothing into this program. Windows "N" editions lack the
/// media parts, and old versions lack screen capture.
pub fn video_recording_possible() -> bool {
    let system = system_folder().join("System32");
    ["mfplat.dll", "mfreadwrite.dll", "GraphicsCapture.dll"]
        .iter()
        .all(|file| system.join(file).is_file())
}

/// The window stays visible to the user but is left out of screen captures.
pub fn exclude_from_capture(window: isize) -> Result<()> {
    // SAFETY: a stale handle gives an error.
    unsafe { SetWindowDisplayAffinity(HWND(window as *mut _), WDA_EXCLUDEFROMCAPTURE) }
        .context("The window would show in the video")
}

/// Opens a file with the program that the user chose for it.
pub fn open_file(file: &Path) -> Result<()> {
    if !file.is_file() {
        bail!("The file is not there any more");
    }
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` ends with a zero and lives through the call.
    let answer = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are errors.
    if answer.0 as usize <= 32 {
        bail!("No program could open the file");
    }
    Ok(())
}

/// Opens the folder of a file with the file selected.
pub fn show_in_folder(file: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    if !file.is_file() {
        bail!("The file is not there any more");
    }
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(file);
    argument.push("\"");
    std::process::Command::new(system_folder().join("explorer.exe"))
        // Explorer reads its arguments in its own way.
        .raw_arg(argument)
        .spawn()
        .context("The folder could not be opened")?;
    Ok(())
}

unsafe extern "system" fn frame_procedure(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: passes the arguments of the system on unchanged.
    unsafe { DefWindowProcW(w, m, a, b) }
}

struct Strips(Vec<HWND>);

impl Drop for Strips {
    fn drop(&mut self) {
        for window in &self.0 {
            // SAFETY: our own windows, made and dropped on the same thread.
            let _ = unsafe { DestroyWindow(*window) };
        }
    }
}

/// Red strips above all windows, left out of screen captures, that let clicks through. They have
/// no pixel buffers, so they cost almost nothing. Call it, and drop the result, on a thread with a
/// message loop. Fails without showing anything when the strips would appear in captures.
pub fn red_strips(strips: &[Rect]) -> Result<Box<dyn Any>> {
    let mut made = Strips(Vec::new());
    // SAFETY: the class name and the procedure are static. A second registration fails and is
    // harmless. The brush belongs to the class for the life of the program.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        static CLASS: std::sync::Once = std::sync::Once::new();
        CLASS.call_once(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(frame_procedure),
                hInstance: instance.into(),
                lpszClassName: w!("SpyglassRecordingFrame"),
                // Blue, green, red.
                hbrBackground: CreateSolidBrush(COLORREF(0x002D_2DE0)),
                ..Default::default()
            });
        });
        for r in strips {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
                w!("SpyglassRecordingFrame"),
                w!("Spyglass recording frame"),
                WS_POPUP,
                r.x,
                r.y,
                r.width as i32,
                r.height as i32,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            made.0.push(window);
            SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)?;
        }
        for window in &made.0 {
            let _ = ShowWindow(*window, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(*window);
        }
    }
    Ok(Box::new(made))
}
