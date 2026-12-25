//! The content of one window, also where other windows lie over it. `PrintWindow` asks the window
//! manager for it, needs no graphics device and leaves nothing in memory.
use super::{
    capture::Canvas,
    window_list::{attribute, frame},
    PhysicalPixels,
};
use anyhow::{ensure, Context, Result};
use spyglass_core::{Bitmap, Rect};
use std::{sync::mpsc, time::Duration};
use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, IsHungAppWindow, IsWindow, IsZoomed, GWL_STYLE,
    PW_RENDERFULLCONTENT, WINDOW_STYLE, WS_CAPTION, WS_THICKFRAME,
};

/// A program that is busy answers late. The capture then uses the frozen screen.
const PATIENCE: Duration = Duration::from_millis(1500);

pub fn take(window: u64) -> Result<Bitmap> {
    let (send, answer) = mpsc::channel();
    // A window that stops answering holds this thread, never the capture.
    std::thread::spawn(move || {
        let _ = send.send(print(window));
    });
    answer
        .recv_timeout(PATIENCE)
        .context("The window does not answer")?
}

fn print(window: u64) -> Result<Bitmap> {
    let _pixels = PhysicalPixels::enter();
    let window = HWND(window as usize as *mut _);
    // SAFETY: Windows checks the handle.
    unsafe {
        ensure!(IsWindow(Some(window)).as_bool(), "The window is closed");
        ensure!(
            !IsHungAppWindow(window).as_bool(),
            "The window does not answer"
        );
    }
    let mut whole = RECT::default();
    // SAFETY: the pointer is valid for the call.
    unsafe { GetWindowRect(window, &mut whole) }.context("The window is closed")?;
    let size = |from: i32, to: i32| (to - from).max(0) as u32;
    let (width, height) = (size(whole.left, whole.right), size(whole.top, whole.bottom));
    ensure!(width > 0 && height > 0, "The window is empty");
    let canvas = Canvas::new(width, height)?;
    // SAFETY: the picture is as large as the window, and both live during the call.
    let printed = unsafe {
        PrintWindow(
            window,
            canvas.dc.0,
            PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT),
        )
    };
    ensure!(printed.as_bool(), "The window gives no picture");
    let image = canvas.to_bitmap(vec![0; width as usize * height as usize * 4])?;
    // The invisible border for resizing is part of the window but not of what people see.
    let seen = frame(window).context("The window is closed")?;
    let inside = Rect::new(
        seen.x - whole.left,
        seen.y - whole.top,
        seen.width,
        seen.height,
    );
    let image = image
        .crop(drawn_part(window, inside))
        .context("The window is empty")?;
    ensure!(!is_blank(&image), "The window gives an empty picture");
    Ok(image)
}

/// A program that does not know about scaling draws itself small, and Windows enlarges that on the
/// screen but not here. The small picture is whole and sharp, so keep that and leave the empty rest.
fn drawn_part(window: HWND, inside: Rect) -> Rect {
    // SAFETY: plain values only.
    let own = unsafe { GetDpiForWindow(window) };
    let screen = monitor_dpi(window);
    if own == 0 || own >= screen {
        return inside;
    }
    let small = |v: u32| (u64::from(v) * u64::from(own) / u64::from(screen)) as u32;
    let along = |v: i32| small(v.unsigned_abs()) as i32 * v.signum();
    Rect::new(
        along(inside.x),
        along(inside.y),
        small(inside.width),
        small(inside.height),
    )
}

fn monitor_dpi(window: HWND) -> u32 {
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: both pointers are valid for the call. The default stays when it fails.
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    dpi
}

/// One colour everywhere. Windows with protected content and some games give this.
fn is_blank(image: &Bitmap) -> bool {
    let pixels = image.pixels().as_chunks::<4>().0;
    pixels.iter().all(|p| p == &pixels[0])
}

/// The radius of the round corners that Windows 11 gives to a window. 0 for square ones.
pub fn corner(window: HWND) -> u32 {
    // Windows 10 does not know this attribute.
    let points = match attribute::<u32>(window, DWMWA_WINDOW_CORNER_PREFERENCE) {
        // Windows decides: normal windows with a frame are round.
        Some(0) => {
            // SAFETY: plain values only.
            let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32);
            match style.contains(WS_CAPTION) || style.contains(WS_THICKFRAME) {
                true => 8,
                false => 0,
            }
        }
        Some(2) => 8,
        Some(3) => 4,
        _ => 0,
    };
    // SAFETY: plain values only.
    let zoomed = unsafe { IsZoomed(window) }.as_bool();
    if points == 0 || zoomed || is_arranged(window) {
        return 0;
    }
    // The scale of the monitor: a program that does not know about scaling reports 96 for itself.
    let dpi = monitor_dpi(window);
    (points * dpi + 48) / 96
}

/// Snapped to a side of the screen. Such windows have square corners.
fn is_arranged(window: HWND) -> bool {
    type IsWindowArranged = unsafe extern "system" fn(HWND) -> BOOL;
    // SAFETY: user32 stays loaded, and Microsoft documents this signature. The function has no
    // entry in the import library, so it is looked up.
    unsafe {
        let Ok(user) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        GetProcAddress(user, s!("IsWindowArranged")).is_some_and(|f| {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, IsWindowArranged>(f)(window)
                .as_bool()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_POPUP,
    };

    #[test]
    fn corners_follow_the_window() {
        let make = |style| {
            // SAFETY: a system class and constant texts. The window is never shown.
            unsafe {
                let (none, class) = (WINDOW_EX_STYLE(0), w!("STATIC"));
                CreateWindowExW(
                    none,
                    class,
                    w!("corner"),
                    style,
                    0,
                    0,
                    200,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            }
        };
        let (normal, bare) = (make(WS_OVERLAPPEDWINDOW), make(WS_POPUP));
        let known = attribute::<u32>(normal, DWMWA_WINDOW_CORNER_PREFERENCE);
        println!("preference {known:?}, corner {}", corner(normal));
        assert_eq!(corner(bare), 0);
        // Windows 11 only.
        if known.is_some() {
            assert!(corner(normal) >= 8);
            for (preference, round) in [(1u32, false), (2, true), (3, true)] {
                // SAFETY: the attribute is a u32.
                unsafe {
                    let value = (&raw const preference).cast();
                    DwmSetWindowAttribute(bare, DWMWA_WINDOW_CORNER_PREFERENCE, value, 4).unwrap();
                }
                assert_eq!(corner(bare) > 0, round, "{preference}");
            }
        }
        // SAFETY: made on this thread.
        unsafe {
            DestroyWindow(normal).unwrap();
            DestroyWindow(bare).unwrap();
        }
    }
}
