//! Opens the real file dialog on a desktop of its own, which is never on the screen. A second thread
//! presses its buttons with window messages. The user sees nothing, and no key or click is sent.
//! This file is a separate program, so the memory that it reports belongs to the dialog.
#![cfg(windows)]
use spyglass_platform::{ask_save_path, SaveRequest};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::*;

const DESKTOP_ALL: u32 = 0x000f_01ff;

fn private_mb() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&c) as u32;
    // SAFETY: the structure and its size belong together.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size) }.unwrap();
    c.PrivateUsage as f64 / 1_048_576.0
}

unsafe extern "system" fn dialog(window: HWND, found: LPARAM) -> BOOL {
    let mut name = [0u16; 32];
    // SAFETY: the buffer has a length, and `found` is the variable in `press`.
    unsafe {
        let length = GetClassNameW(window, &mut name) as usize;
        if String::from_utf16_lossy(&name[..length]) == "#32770"
            && IsWindowVisible(window).as_bool()
        {
            *(found.0 as *mut HWND) = window;
        }
    }
    true.into()
}

/// Runs the dialog on the private desktop and presses `button` when it is there.
fn run(request: SaveRequest, button: MESSAGEBOX_RESULT) -> Option<PathBuf> {
    let (send, thread) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        // SAFETY: this thread has no windows yet. The handle stays open until the process ends.
        unsafe {
            let desktop = CreateDesktopW(
                w!("spyglass-save-test"),
                None,
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_ALL,
                None,
            )
            .unwrap();
            SetThreadDesktop(desktop).unwrap();
            let current = GetThreadDesktop(GetCurrentThreadId()).unwrap();
            assert_eq!(current.0, desktop.0, "still on the desktop of the user");
            send.send(GetCurrentThreadId()).unwrap();
        }
        ask_save_path(&request).unwrap()
    });
    let thread = thread.recv().unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    while !worker.is_finished() {
        assert!(Instant::now() < end, "the dialog did not close");
        let mut found = HWND::default();
        // SAFETY: the callback writes to `found` during the call only. The messages go to the
        // dialog of this program.
        unsafe {
            let _ = EnumThreadWindows(thread, Some(dialog), LPARAM(&raw mut found as isize));
            if !found.is_invalid() {
                std::thread::sleep(Duration::from_millis(1500));
                let press = WPARAM(button.0 as usize);
                let _ = PostMessageW(Some(found), WM_COMMAND, press, LPARAM(0));
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    worker.join().unwrap()
}

#[test]
fn the_dialog_gives_the_path_or_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let request = SaveRequest {
        title: "Save the capture as".into(),
        folder: folder.path().into(),
        name: folder.path().join("berth 9").to_string_lossy().into_owned(),
        kinds: vec![
            ("PNG picture".into(), "png".into()),
            ("JPEG picture".into(), "jpg".into()),
        ],
        kind: 1,
    };
    let before = private_mb();
    assert_eq!(run(request.clone(), IDCANCEL), None);
    println!(
        "private memory: {before:.1} MB before, {:.1} MB after",
        private_mb()
    );
    let path = run(request, IDOK).unwrap();
    assert_eq!(path.file_name().unwrap(), "berth 9.jpg");
    assert!(!path.exists(), "the dialog itself writes nothing");
}
