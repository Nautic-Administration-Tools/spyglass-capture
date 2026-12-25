//! Whether the user sees the desktop at all. The sign-in screen, permission prompts and a screen
//! saver with a password have a desktop of their own, which no normal program may open.
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop,
    DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, HDESK, UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentThreadId;

pub fn screen_is_locked() -> bool {
    // SAFETY: plain values. The opened handle is closed below. The handle of this thread is only
    // borrowed and must not be closed.
    unsafe {
        let Ok(input) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
        else {
            return true;
        };
        let shown = name(input);
        let _ = CloseDesktop(input);
        let ours = GetThreadDesktop(GetCurrentThreadId()).ok().and_then(name);
        // When a name is missing we do not know, and the picture itself decides.
        shown.zip(ours).is_some_and(|(shown, ours)| shown != ours)
    }
}

fn name(desktop: HDESK) -> Option<String> {
    let mut text = [0u16; 64];
    let size = size_of_val(&text) as u32;
    // SAFETY: the buffer is valid for the call and its size in bytes is given.
    unsafe {
        let buffer = Some(text.as_mut_ptr().cast());
        GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, buffer, size, None).ok()?;
    }
    let length = text.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&text[..length]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};

    /// The way back from a locked screen, without locking the PC: a thread that lives on a desktop
    /// which nobody sees.
    #[test]
    fn another_desktop_on_the_screen_counts_as_locked() {
        const ALL: u32 = 0x000f_01ff;
        let elsewhere = std::thread::spawn(|| {
            // SAFETY: this thread has no windows, and the desktop is ours.
            unsafe {
                let flags = DESKTOP_CONTROL_FLAGS(0);
                let own =
                    CreateDesktopW(w!("spyglass-lock-test"), None, None, flags, ALL, None).unwrap();
                SetThreadDesktop(own).unwrap();
                assert_eq!(name(own).as_deref(), Some("spyglass-lock-test"));
                screen_is_locked()
            }
        });
        assert!(elsewhere.join().unwrap());
        println!("the PC is locked now: {}", screen_is_locked());
    }
}
