//! Two small windows of our own for a moment, without the keyboard. The back one must give its own
//! colour also where the front one covers it.
#![cfg(windows)]
use spyglass_core::Rect;
use spyglass_platform::{enable_high_dpi, window_list};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, EndPaint, FillRect, GetStockObject, BLACK_BRUSH, HBRUSH,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_UNAWARE,
    DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
};
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn paint(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: the usual painting of a window by its own thread.
    unsafe {
        if message == WM_PAINT {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut p);
            let mut r = Default::default();
            let _ = GetClientRect(window, &mut r);
            let color = GetWindowLongPtrW(window, GWLP_USERDATA) as u32;
            FillRect(dc, &r, CreateSolidBrush(COLORREF(color)));
            // A mark, so the picture has more than one colour.
            (r.right, r.bottom) = (20, 20);
            FillRect(dc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            let _ = EndPaint(window, &p);
            return LRESULT(0);
        }
        DefWindowProcW(window, message, a, b)
    }
}

struct Shown(HWND);
impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: made on this thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn show(style: WINDOW_STYLE, x: i32, color: u32) -> Shown {
    // SAFETY: the class exists and all texts are constants.
    unsafe {
        let program = HINSTANCE(GetModuleHandleW(None).unwrap().0);
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_APPWINDOW,
            w!("spyglass-picture"),
            w!("Spyglass test"),
            style,
            x,
            60,
            320,
            200,
            None,
            None,
            Some(program),
            None,
        )
        .unwrap();
        SetWindowLongPtrW(window, GWLP_USERDATA, color as isize);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        Shown(window)
    }
}

fn pump() {
    for _ in 0..30 {
        let mut m = MSG::default();
        // SAFETY: messages of this thread.
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_covered_window_gives_its_own_content() {
    enable_high_dpi().unwrap();
    // SAFETY: a constant name and a function that lives as long as the program.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(paint),
            lpszClassName: w!("spyglass-picture"),
            hInstance: HINSTANCE(GetModuleHandleW(None).unwrap().0),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
    }
    let back = show(WS_OVERLAPPEDWINDOW, 60, 0x0000_c800); // green
    let front = show(WS_POPUP, 120, 0x0000_00f0); // red
    pump();
    let list = window_list();
    let id = back.0 .0 as usize as u64;
    // The list skips our own process, so ask for the picture directly.
    let image = std::thread::scope(|s| {
        let work = s.spawn(|| list.picture(id));
        // The window must answer while the other thread waits.
        while !work.is_finished() {
            pump();
        }
        work.join().unwrap()
    })
    .unwrap();
    drop(front);
    let (width, height) = (image.width(), image.height());
    let count = |color: [u8; 4]| {
        let all = image.pixels().as_chunks::<4>().0;
        all.iter().filter(|p| **p == color).count()
    };
    println!("{width} x {height}, corner {:?}", image.pixel(0, 0));
    assert!((250..=330).contains(&width) && (150..=210).contains(&height));
    assert_eq!(
        count([240, 0, 0, 255]),
        0,
        "the front window is in the picture"
    );
    let whole = Rect::new(0, 0, width, height);
    assert!(count([0, 200, 0, 255]) as u32 > whole.width * whole.height / 2);

    // Old programs that know nothing of scaling: Windows enlarges them on a scaled screen.
    for old in [
        DPI_AWARENESS_CONTEXT_UNAWARE,
        DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
    ] {
        // SAFETY: plain values for this thread, undone below.
        let old = unsafe {
            let ours = SetThreadDpiAwarenessContext(old);
            let old = show(WS_OVERLAPPEDWINDOW, 100, 0x0000_c800);
            SetThreadDpiAwarenessContext(ours);
            old
        };
        pump();
        let id = old.0 .0 as usize as u64;
        let image = std::thread::scope(|s| {
            let work = s.spawn(|| list.picture(id));
            while !work.is_finished() {
                pump();
            }
            work.join().unwrap()
        })
        .unwrap();
        let green = image.pixels().as_chunks::<4>().0.iter();
        let green = green.filter(|p| **p == [0, 200, 0, 255]).count() as f64;
        let share = green / f64::from(image.width() * image.height());
        println!(
            "old program: {} x {}, {share:.2} filled",
            image.width(),
            image.height()
        );
        assert!(share > 0.7, "only a corner of the picture is filled");
    }

    drop(back);
    assert!(list.picture(id).is_err(), "a closed window gives an error");
}
