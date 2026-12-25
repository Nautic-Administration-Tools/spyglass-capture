//! Capture through Windows.Graphics.Capture, of one tiny window that this test makes itself and
//! fills with one colour. The capture takes the content of that window only, so nothing else of
//! the screen is read.
#![cfg(all(windows, feature = "recording"))]
use spyglass_platform::{prepare_recording, recording::Pictures, ScreenPictures};
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CreateSolidBrush, UpdateWindow},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
            RegisterClassW, ShowWindow, MSG, PM_REMOVE, SW_SHOWNOACTIVATE, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

unsafe extern "system" fn procedure(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: passes the arguments of the system on unchanged.
    unsafe { DefWindowProcW(w, m, a, b) }
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: a local message for this thread.
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: the message was just received.
        unsafe { DispatchMessageW(&message) };
    }
}

#[test]
fn the_colour_of_our_own_window_arrives() {
    // Windows gives no picture of a window on the servers of GitHub, which have no real desktop.
    if std::env::var_os("GITHUB_ACTIONS").is_some() {
        eprintln!("skipped: no desktop here");
        return;
    }
    let _ = spyglass_platform::enable_high_dpi();
    prepare_recording().unwrap();
    // SAFETY: a class and a window of this thread, destroyed below. The brush is given to the class.
    let window = unsafe {
        let instance = GetModuleHandleW(None).unwrap();
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: w!("SpyglassRecordingTest"),
            // Blue, green, red.
            hbrBackground: CreateSolidBrush(COLORREF(0x00BE_3C14)),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class.lpszClassName,
            w!("recording test"),
            WS_POPUP,
            0,
            0,
            96,
            64,
            None,
            None,
            Some(class.hInstance),
            None,
        )
        .unwrap();
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(window);
        window
    };
    pump();
    let start = Instant::now();
    let mut pictures = ScreenPictures::of_window(window.0 as isize, 96, 64).unwrap();
    assert_eq!(pictures.size(), (96, 64));
    let mut picture = Vec::new();
    let mut seen = None;
    while start.elapsed() < Duration::from_millis(1800) && seen != Some([0xBE, 0x3C, 0x14]) {
        pump();
        if pictures.newest(&mut picture).unwrap() {
            let middle = (32 * 96 + 48) * 4;
            seen = Some([picture[middle], picture[middle + 1], picture[middle + 2]]);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(pictures);
    // SAFETY: our own window.
    unsafe { DestroyWindow(window) }.unwrap();
    let seen = seen.expect("no picture arrived");
    assert_eq!(picture.len(), 96 * 64 * 4);
    let wanted = [0xBE, 0x3C, 0x14];
    let off = seen
        .iter()
        .zip(wanted)
        .map(|(a, b): (&u8, u8)| a.abs_diff(b))
        .max();
    assert!(off <= Some(3), "{seen:?} in blue, green, red");
}

/// The frame is made and removed, and Windows accepts that it stays out of captures.
#[test]
fn the_frame_strips_can_be_made_and_left_out_of_captures() {
    let _ = spyglass_platform::enable_high_dpi();
    let strips = [spyglass_core::Rect::new(0, 0, 8, 2)];
    drop(spyglass_platform::red_strips(&strips).unwrap());
}
