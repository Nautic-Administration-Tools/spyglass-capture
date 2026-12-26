//! Things the window toolkit cannot do for our own windows, and the local time zone.
use super::PhysicalPixels;
use anyhow::{ensure, Context, Result};
use spyglass_core::Rect;
use windows::core::BOOL;
use windows::Win32::Foundation::{COLORREF, FILETIME, HWND, POINT, SYSTEMTIME};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Accepts only windows of this program.
fn own(window: isize) -> Result<HWND> {
    let window = HWND(window as *mut _);
    let mut process = 0;
    // SAFETY: Windows checks the handle and writes one number.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    // SAFETY: no arguments.
    ensure!(
        process == unsafe { GetCurrentProcessId() },
        "This is not a window of Spyglass Capture"
    );
    Ok(window)
}

fn add_style(window: HWND, style: WINDOW_EX_STYLE) {
    // SAFETY: the handle was checked, and this index holds the extended style bits.
    unsafe {
        let old = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let new = old | style.0 as isize;
        if new != old {
            SetWindowLongPtrW(window, GWL_EXSTYLE, new);
        }
    }
}

/// Hides one of our windows from the taskbar and from Alt+Tab. Without `takes_focus`, a click does
/// not give it the keyboard. winit resets these styles when it shows a window, so call this before
/// and after showing.
pub fn make_tool_window(window: isize, takes_focus: bool) -> Result<()> {
    let window = own(window)?;
    let quiet = if takes_focus {
        WINDOW_EX_STYLE(0)
    } else {
        WS_EX_NOACTIVATE
    };
    add_style(window, WS_EX_TOOLWINDOW | quiet);
    Ok(())
}

/// 1 is solid and 0 is invisible. The first call for a window clears its picture, so make it
/// before showing.
pub fn set_window_opacity(window: isize, opacity: f32) -> Result<()> {
    let window = own(window)?;
    add_style(window, WS_EX_LAYERED);
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    // SAFETY: the handle was checked; the other values are plain.
    unsafe { SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA) }
        .context("The window could not fade")
}

/// Shows one of our windows above all others, without animation and without the keyboard.
pub fn show_window(window: isize) -> Result<()> {
    let window = own(window)?;
    let off = BOOL::from(true);
    let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    // SAFETY: the handle was checked, and the attribute is a BOOL. Without it the window fades in.
    unsafe {
        let size = size_of::<BOOL>() as u32;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const off).cast(),
            size,
        );
        SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)
    }
    .context("Windows could not show the window")
}

/// The part that the taskbar leaves free on the monitor nearest to the middle of `area`.
pub fn work_area(area: Rect) -> Result<Rect> {
    let _physical = PhysicalPixels::enter();
    let middle = POINT {
        x: area.x + area.width as i32 / 2,
        y: area.y + area.height as i32 / 2,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is valid and states its own size.
    let found = unsafe {
        let monitor = MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
    };
    ensure!(found.as_bool(), "Windows did not describe the screen");
    let r = info.rcWork;
    Ok(Rect::new(
        r.left,
        r.top,
        r.left.abs_diff(r.right),
        r.top.abs_diff(r.bottom),
    ))
}

/// Lets a program that we just started come to the front. Windows allows it only when the user
/// used one of our windows last, so this may do nothing.
pub fn allow_foreground(process: u32) {
    // SAFETY: a plain value.
    let _ = unsafe { AllowSetForegroundWindow(process) };
}

/// Minutes from UTC to local time at this moment, with summer time. Zero when Windows cannot tell.
pub fn utc_offset_minutes(unix_ms: i64) -> i32 {
    offset(unix_ms).unwrap_or(0)
}

fn offset(unix_ms: i64) -> Option<i32> {
    /// 100 ns steps from 1601 to 1970, and in one minute.
    const EPOCH: i64 = 116_444_736_000_000_000;
    const MINUTE: i64 = 600_000_000;
    let ticks = unix_ms.checked_mul(10_000)?.checked_add(EPOCH)?;
    let split = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: u32::try_from(ticks >> 32).ok()?,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut back = FILETIME::default();
    // SAFETY: all pointers are to values on this stack. `None` is the current time zone.
    unsafe {
        FileTimeToSystemTime(&split, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        SystemTimeToFileTime(&local, &mut back).ok()?;
    }
    let local = i64::from(back.dwHighDateTime) << 32 | i64::from(back.dwLowDateTime);
    // SYSTEMTIME keeps milliseconds, so round to the nearest minute.
    i32::try_from((local - ticks + MINUTE / 2).div_euclid(MINUTE)).ok()
}

/// A program that is started and left alone would hold the pipes of this one open, and whoever reads
/// them would wait for its end too.
pub fn keep_own_lines() {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
    let lines = [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ];
    for line in lines.into_iter().filter(|l| !l.is_null()) {
        // SAFETY: a handle of this process. Without one, the call fails and nothing happens.
        let _ = unsafe {
            SetHandleInformation(HANDLE(line), HANDLE_FLAG_INHERIT.0, Default::default())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_zone_is_plausible_and_stable() {
        let january = 1_768_478_400_000;
        let minutes = utc_offset_minutes(january);
        assert!((-12 * 60..=14 * 60).contains(&minutes) && minutes % 15 == 0);
        assert_eq!(utc_offset_minutes(january + 1), minutes);
        assert_eq!(utc_offset_minutes(i64::MAX), 0);
    }

    #[test]
    fn the_work_area_lies_inside_a_screen() {
        let work = work_area(Rect::new(0, 0, 10, 10)).unwrap();
        assert!(work.width > 0 && work.height > 0);
    }

    #[test]
    fn windows_of_other_programs_are_refused() {
        // SAFETY: no arguments; the desktop window belongs to Windows.
        let desktop = unsafe { GetDesktopWindow() }.0 as isize;
        assert!(make_tool_window(desktop, false).is_err());
        assert!(set_window_opacity(desktop, 0.5).is_err());
        assert!(show_window(desktop).is_err());
        assert!(make_tool_window(0, true).is_err());
    }
}
