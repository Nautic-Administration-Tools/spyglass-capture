//! Uses a window station without a screen. Each station has a clipboard of its own, so the user's
//! clipboard is neither read nor changed. This file is a separate program because the switch is process-wide.
#![cfg(windows)]
use spyglass_core::Bitmap;
use spyglass_platform::clipboard;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::StationsAndDesktops::*;

const CF_BITMAP: u32 = 2;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
const ALL_ACCESS: u32 = 0x000f_037f;
const DESKTOP_ALL: u32 = 0x000f_01ff;

/// Panics unless this process has really left the user's station.
fn use_private_clipboard() {
    // SAFETY: the handles stay open until the process ends. The thread has no windows yet.
    unsafe {
        let original = GetProcessWindowStation().unwrap();
        let station = CreateWindowStationW(None, 0, ALL_ACCESS, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(
            w!("spyglass-test"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_ALL,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
        let current = GetProcessWindowStation().unwrap();
        assert!(current == station && current != original);
        // Windows gives every unnamed station of a sign-in the same name, and another program may
        // keep it alive, so an earlier run can have left something. It is never the user's.
        let mut name = [0u16; 64];
        let size = size_of_val(&name) as u32;
        let target = Some(name.as_mut_ptr().cast());
        GetUserObjectInformationW(HANDLE(station.0), UOI_NAME, target, size, None).unwrap();
        assert!(String::from_utf16_lossy(&name).starts_with("Service-"));
        empty_clipboard();
    }
}

fn empty_clipboard() {
    // SAFETY: opened and closed on this thread.
    unsafe {
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        CloseClipboard().unwrap();
    }
}

fn bytes(format: u32) -> Vec<u8> {
    // SAFETY: the clipboard is open during the copy and owns the locked memory.
    unsafe {
        OpenClipboard(None).unwrap();
        let memory = HGLOBAL(GetClipboardData(format).unwrap().0);
        let source = GlobalLock(memory).cast::<u8>();
        let data = std::slice::from_raw_parts(source, GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        CloseClipboard().unwrap();
        data
    }
}

fn offer_only(format: u32, data: &[u8]) {
    // SAFETY: the memory has room for `data` and passes to the clipboard.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len()).unwrap();
        std::ptr::copy_nonoverlapping(data.as_ptr(), GlobalLock(memory).cast(), data.len());
        let _ = GlobalUnlock(memory);
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        SetClipboardData(format, Some(HANDLE(memory.0))).unwrap();
        CloseClipboard().unwrap();
    }
}

fn offered(format: u32) -> bool {
    // SAFETY: plain values.
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

#[test]
#[ignore = "changes a clipboard, though a private one"]
fn pictures_and_text_survive_the_clipboard() {
    use_private_clipboard();
    let clipboard = clipboard();
    assert_eq!(clipboard.image().unwrap(), None);

    // Transparent picture: every form is offered and transparency survives.
    let clear = Bitmap::from_rgba(2, 1, vec![200, 100, 50, 128, 1, 2, 3, 255]).unwrap();
    clipboard.set_image(&clear).unwrap();
    // SAFETY: a constant name.
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    assert!([png, CF_DIB, CF_DIBV5, CF_BITMAP].into_iter().all(offered));
    assert!(bytes(png).starts_with(b"\x89PNG"));
    assert_eq!(bytes(CF_DIB)[..4], 40u32.to_le_bytes());
    assert_eq!(
        bytes(CF_DIB)[40..44],
        [152, 177, 227, 255],
        "placed on white, blue first"
    );
    assert_eq!(bytes(CF_DIBV5)[..4], 124u32.to_le_bytes());
    assert_eq!(bytes(CF_DIBV5)[124..128], [50, 100, 200, 128]);
    assert_eq!(clipboard.image().unwrap(), Some(clear.clone()));

    // Opaque picture: Windows itself still offers the newer bitmap form.
    let solid = Bitmap::from_rgba(1, 2, vec![9, 8, 7, 255, 6, 5, 4, 255]).unwrap();
    clipboard.set_image(&solid).unwrap();
    assert!([png, CF_DIB, CF_DIBV5, CF_BITMAP].into_iter().all(offered));
    assert_eq!(clipboard.image().unwrap(), Some(solid.clone()));

    // A program that offers a classic bitmap only.
    offer_only(CF_DIB, &bytes(CF_DIB));
    assert!(!offered(png));
    assert_eq!(clipboard.image().unwrap(), Some(solid));

    // The newer form only. Windows derives the classic one from it, which shows that Windows
    // finds the pixels where we put them.
    clipboard.set_image(&clear).unwrap();
    offer_only(CF_DIBV5, &bytes(CF_DIBV5));
    assert_eq!(clipboard.image().unwrap(), Some(clear));
    let derived = bytes(CF_DIB);
    let start = if derived[16] == 3 { 52 } else { 40 };
    assert_eq!(derived[start..start + 3], [50, 100, 200]);

    clipboard.set_text("First €\nSecond").unwrap();
    let wide: Vec<u8> = "First €\r\nSecond\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert!(bytes(CF_UNICODETEXT).starts_with(&wide));
    assert_eq!(clipboard.image().unwrap(), None, "text is not a picture");

    // Another holder lets go in time, or not.
    for (held, works) in [(150, true), (1500, false)] {
        let (ready, started) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            // SAFETY: opened and closed on this thread.
            unsafe {
                OpenClipboard(None).unwrap();
                ready.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(held));
                CloseClipboard().unwrap();
            }
        });
        started.recv().unwrap();
        let start = Instant::now();
        let result = clipboard.set_text("after waiting");
        assert_eq!(result.is_ok(), works, "{result:?}");
        assert!(start.elapsed() < Duration::from_millis(1400));
        if let Err(error) = result {
            assert!(error
                .to_string()
                .contains("Another program is using the clipboard"));
        }
        holder.join().unwrap();
    }
    empty_clipboard();
}
