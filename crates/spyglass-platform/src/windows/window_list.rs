//! Windows the user can see and point at, front to back.
use super::PhysicalPixels;
use crate::{WindowInfo, WindowList};
use anyhow::{Context, Result};
use spyglass_core::{Bitmap, Rect};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct DesktopWindows;

impl WindowList for DesktopWindows {
    fn windows(&self) -> Result<Vec<WindowInfo>> {
        list(Some(std::process::id()))
    }
    fn picture(&self, window: u64) -> Result<Bitmap> {
        super::window_picture::take(window)
    }
}

fn list(skipped_process: Option<u32>) -> Result<Vec<WindowInfo>> {
    let _pixels = PhysicalPixels::enter();
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: `push_window` expects a pointer to this vector and runs only during the call.
    unsafe { EnumWindows(Some(push_window), LPARAM(&raw mut handles as isize)) }
        .context("Windows could not list the open windows")?;
    let desktop = desktop_area();
    let mut names = HashMap::new();
    let mut found = Vec::new();
    // Everything visible so far, also what the user would not call a window, such as the taskbar.
    let mut above: Vec<Rect> = Vec::new();
    for window in handles {
        let Some(area) = visible_area(window, desktop) else {
            continue;
        };
        if let Some(info) = describe(window, area, skipped_process, &mut names) {
            let covered = above.iter().any(|a| a.intersect(&area).is_some());
            found.push(WindowInfo { covered, ..info });
        }
        above.push(area);
    }
    Ok(found)
}

unsafe extern "system" fn push_window(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: both callers pass a pointer to a vector that outlives the enumeration.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn desktop_area() -> Rect {
    // SAFETY: plain values only.
    let metric = |index| unsafe { GetSystemMetrics(index) };
    Rect::new(
        metric(SM_XVIRTUALSCREEN),
        metric(SM_YVIRTUALSCREEN),
        metric(SM_CXVIRTUALSCREEN).max(0) as u32,
        metric(SM_CYVIRTUALSCREEN).max(0) as u32,
    )
}

/// Where a window covers others. `None` when it shows nothing on the desktop, and for overlays that
/// pass clicks through: they would hide the window below them from the user's pointer.
fn visible_area(window: HWND, desktop: Rect) -> Option<Rect> {
    // SAFETY: plain values only.
    if !unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() } {
        return None;
    }
    if style(window).contains(WS_EX_LAYERED | WS_EX_TRANSPARENT) || cloaked(window) {
        return None;
    }
    frame(window).filter(|area| area.intersect(&desktop).is_some())
}

fn style(window: HWND) -> WINDOW_EX_STYLE {
    // SAFETY: plain values only.
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32)
}

/// `None` for anything the user would not call a window. A window that closes meanwhile fails one
/// of the calls and is left out as well.
fn describe(
    window: HWND,
    area: Rect,
    skipped_process: Option<u32>,
    names: &mut HashMap<u32, String>,
) -> Option<WindowInfo> {
    let process = process_of(window);
    if process == 0 || Some(process) == skipped_process {
        return None;
    }
    let style = style(window);
    if style.contains(WS_EX_TOOLWINDOW) && !style.contains(WS_EX_APPWINDOW) {
        return None;
    }
    let title = read_text(|buffer| {
        // SAFETY: the buffer carries its own length.
        unsafe { GetWindowTextW(window, buffer) }
    });
    let class = read_text(|buffer| {
        // SAFETY: the buffer carries its own length.
        unsafe { GetClassNameW(window, buffer) }
    });
    // The wallpaper and desktop icons are windows too.
    if title.trim().is_empty() || class == "Progman" || class == "WorkerW" {
        return None;
    }
    // Store apps live in a frame of another program; the app itself is a child window.
    let process = match class.as_str() {
        "ApplicationFrameWindow" => hosted_process(window, process).unwrap_or(process),
        _ => process,
    };
    let app = names
        .entry(process)
        .or_insert_with(|| program_name(process))
        .clone();
    Some(WindowInfo {
        id: window.0 as usize as u64,
        title,
        app,
        area,
        covered: false,
        corner: super::window_picture::corner(window),
    })
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: the pointer is valid for the call; an unknown window leaves zero.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

pub(super) fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    let size = size_of::<T>() as u32;
    // SAFETY: Windows writes at most `size` bytes. Callers use the documented type: u32 or RECT.
    unsafe { DwmGetWindowAttribute(window, which, (&raw mut value).cast::<c_void>(), size) }
        .ok()
        .map(|()| value)
}

/// Hidden by Windows itself: on another virtual desktop, or a suspended Store app.
fn cloaked(window: HWND) -> bool {
    attribute::<u32>(window, DWMWA_CLOAKED).unwrap_or(0) != 0
}

pub(super) fn frame(window: HWND) -> Option<Rect> {
    let r = attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).or_else(|| {
        let mut r = RECT::default();
        // SAFETY: the pointer is valid for the call.
        unsafe { GetWindowRect(window, &mut r) }.ok().map(|()| r)
    })?;
    Some(Rect::new(
        r.left,
        r.top,
        (r.right - r.left).max(0) as u32,
        (r.bottom - r.top).max(0) as u32,
    ))
}

fn read_text(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut buffer = [0u16; 512];
    let length = read(&mut buffer).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

fn hosted_process(frame: HWND, host: u32) -> Option<u32> {
    let mut children: Vec<HWND> = Vec::new();
    // SAFETY: as in `list`.
    let _ = unsafe {
        EnumChildWindows(
            Some(frame),
            Some(push_window),
            LPARAM(&raw mut children as isize),
        )
    };
    children
        .into_iter()
        .map(process_of)
        .find(|p| *p != 0 && *p != host)
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: we opened this handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The program's file name without ".exe". Empty when Windows does not tell.
fn program_name(process: u32) -> String {
    // SAFETY: plain values only.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) })
    else {
        return String::new();
    };
    let handle = Process(handle);
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: `length` states the size of the buffer and receives the number of characters.
    let named = unsafe {
        let text = PWSTR(buffer.as_mut_ptr());
        QueryFullProcessImageNameW(handle.0, PROCESS_NAME_WIN32, text, &mut length)
    };
    if named.is_err() {
        return String::new();
    }
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    std::path::Path::new(&path)
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::COLORREF;

    struct TestWindow(HWND);

    impl TestWindow {
        /// Shown for a moment, almost transparent, without taking the focus.
        fn show(title: PCWSTR, extra: WINDOW_EX_STYLE) -> Self {
            let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | extra;
            // SAFETY: "STATIC" is a system class and all pointers are constants.
            unsafe {
                let window = CreateWindowExW(
                    style,
                    w!("STATIC"),
                    title,
                    WS_POPUP,
                    10,
                    20,
                    60,
                    40,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let shown = Self(window);
                SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA).unwrap();
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                shown
            }
        }
        fn listed(&self, skipped_process: Option<u32>) -> Option<(usize, WindowInfo)> {
            let id = self.0 .0 as usize as u64;
            list(skipped_process)
                .unwrap()
                .into_iter()
                .enumerate()
                .find(|(_, w)| w.id == id)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: created on this thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn only_windows_a_user_would_name_are_listed_front_to_back() {
        let _pixels = PhysicalPixels::enter();
        let back = TestWindow::show(w!("Spyglass test back"), WINDOW_EX_STYLE(0));
        let front = TestWindow::show(w!("Spyglass test front"), WINDOW_EX_STYLE(0));
        // SAFETY: both windows are ours.
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(back.0, Some(front.0), 0, 0, 0, 0, flags).unwrap();
        }
        let (front_place, info) = front.listed(None).unwrap();
        assert_eq!(
            (info.title.as_str(), info.area),
            ("Spyglass test front", Rect::new(10, 20, 60, 40))
        );
        assert!(info.app.starts_with("spyglass_platform"), "{}", info.app);
        let (back_place, info) = back.listed(None).unwrap();
        assert!(back_place > front_place && info.covered);
        assert!(
            front.listed(Some(std::process::id())).is_none(),
            "our own process is skipped"
        );

        assert!(TestWindow::show(w!("tool"), WS_EX_TOOLWINDOW)
            .listed(None)
            .is_none());
        assert!(TestWindow::show(w!("through"), WS_EX_TRANSPARENT)
            .listed(None)
            .is_none());
        assert!(TestWindow::show(w!(" "), WINDOW_EX_STYLE(0))
            .listed(None)
            .is_none());
        // SAFETY: the window is ours.
        let _ = unsafe { ShowWindow(back.0, SW_HIDE) };
        assert!(back.listed(None).is_none());
        // SAFETY: the window is ours.
        let _ = unsafe { ShowWindow(front.0, SW_SHOWMINNOACTIVE) };
        assert!(front.listed(None).is_none());
    }
}
