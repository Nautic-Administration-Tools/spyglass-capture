//! Windows can open Snipping Tool with Print Screen. This reads and changes that user setting.
use super::wide;
use anyhow::{Context, Result};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;

const KEYBOARD: PCWSTR = w!("Control Panel\\Keyboard");
const OPTION: PCWSTR = w!("PrintScreenKeyForSnippingEnabled");
/// Windows 11 22H2, the first version that turns the option on by itself.
const FIRST_BUILD_WITH_OPTION_ON: u32 = 22_621;

/// Whether "Use the Print screen key to open screen capture" is on. A user who never touched the
/// option has no stored value; then this returns the default of the installed Windows version.
pub fn print_screen_opens_snipping_tool() -> Result<bool> {
    let stored = read_flag(HKEY_CURRENT_USER)
        .context("Could not read the Print Screen setting of Windows")?;
    Ok(stored.unwrap_or_else(|| windows_build().unwrap_or(0) >= FIRST_BUILD_WITH_OPTION_ON))
}

/// Changes the user's Windows setting, so call it only after the user agreed. Windows may apply it
/// at the next sign-in.
pub fn set_print_screen_opens_snipping_tool(on: bool) -> Result<()> {
    // Windows would keep the change of a program from the Store to that program.
    if spyglass_core::paths::from_store() {
        super::open_folder("ms-settings:easeofaccess-keyboard".as_ref())?;
        anyhow::bail!(
            "Switch off \"Use the Print screen key to open screen capture\" in the window that \
             opened, and then choose Try again here"
        );
    }
    write_flag(HKEY_CURRENT_USER, on)
        .context("Could not change the Print Screen setting of Windows")
}

fn read_flag(root: HKEY) -> Result<Option<bool>> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the flag limits the type to a 32-bit number, and `size` states the room for it.
    let result = unsafe {
        let target = Some((&raw mut value).cast());
        RegGetValueW(
            root,
            KEYBOARD,
            OPTION,
            RRF_RT_REG_DWORD,
            None,
            target,
            Some(&mut size),
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(result)?;
    Ok(Some(value != 0))
}

fn write_flag(root: HKEY, on: bool) -> Result<()> {
    let value = u32::from(on);
    // SAFETY: the pointer and the size describe `value`, which matches the stated type.
    check(unsafe {
        let source = Some((&raw const value).cast());
        RegSetKeyValueW(
            root,
            KEYBOARD,
            OPTION,
            REG_DWORD.0,
            source,
            size_of::<u32>() as u32,
        )
    })
}

fn check(result: WIN32_ERROR) -> Result<()> {
    Ok(result.ok()?)
}

fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; 32];
    let mut size = size_of_val(&buffer) as u32;
    let key = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    // SAFETY: `size` states the room in bytes. Windows adds the closing zero for this type.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    check(result).ok()?;
    let length = buffer.iter().position(|c| *c == 0)?;
    String::from_utf16_lossy(&buffer[..length]).parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_setting_can_be_read() {
        assert!(windows_build().unwrap() >= 10_000);
        println!(
            "Print Screen opens Snipping Tool: {}",
            print_screen_opens_snipping_tool().unwrap()
        );
    }

    /// Writes to a registry file of its own, never to the user's registry.
    #[test]
    fn writing_is_read_back_from_a_private_registry_file() {
        struct Key(HKEY);
        impl Drop for Key {
            fn drop(&mut self) {
                // SAFETY: opened below.
                let _ = unsafe { RegCloseKey(self.0) };
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let path = wide(folder.path().join("private.dat").to_str().unwrap());
        let mut root = HKEY::default();
        // SAFETY: the path is zero-terminated and `root` receives the handle.
        let loaded = unsafe {
            let private = REG_PROCESS_APPKEY;
            RegLoadAppKeyW(
                PCWSTR(path.as_ptr()),
                &mut root,
                KEY_ALL_ACCESS.0,
                private,
                None,
            )
        };
        check(loaded).unwrap();
        let root = Key(root);
        assert_eq!(read_flag(root.0).unwrap(), None);
        for on in [true, false] {
            write_flag(root.0, on).unwrap();
            assert_eq!(read_flag(root.0).unwrap(), Some(on));
        }
    }
}
