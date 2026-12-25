//! The programs that run: their tree, their windows and the name in their file.
use crate::recording::{Program, Watch};
use anyhow::{Context, Result};
use windows::{
    core::{BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_TIMEOUT},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId,
            IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
        },
    },
};

pub(super) fn running() -> Result<Vec<Program>> {
    let mut found = Vec::new();
    // SAFETY: `entry` states its size, and the snapshot is closed below.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .context("Windows gave no list of programs")?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(all, &mut entry);
        while more.is_ok() {
            let end = entry.szExeFile.iter().position(|c| *c == 0);
            found.push(Program {
                process: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                file: String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or(0)]),
            });
            more = Process32NextW(all, &mut entry);
        }
        let _ = CloseHandle(all);
    }
    Ok(found)
}

/// A handle on a process, to ask whether it still runs.
pub(super) struct Running(HANDLE);

impl Running {
    pub fn of(process: u32) -> Option<Self> {
        // SAFETY: a number that is not in use gives an error. The handle is closed on drop.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) };
        Some(Self(handle.ok()?))
    }
}

impl Watch for Running {
    fn ended(&self) -> bool {
        // SAFETY: the handle is open. It does not wait.
        unsafe { WaitForSingleObject(self.0, 0) != WAIT_TIMEOUT }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: the handle is owned and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(super) fn windowed() -> Result<Vec<u32>> {
    let mut found: Vec<u32> = Vec::new();
    // SAFETY: `add` gets the address of `found`, which lives until the call returns.
    unsafe { EnumWindows(Some(add), LPARAM((&raw mut found) as isize)) }
        .context("Windows gave no list of windows")?;
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// # Safety
/// Only for `windowed`: `list` is the address of its vector.
unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
    let normal = IsWindowVisible(window).as_bool()
        && cloaked == 0
        && GetWindowTextLengthW(window) > 0
        && GetWindow(window, GW_OWNER).map_or(true, |owner| owner.is_invalid())
        && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0;
    if normal {
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        (*(list.0 as *mut Vec<u32>)).push(process);
    }
    true.into()
}

fn path_of(process: u32) -> Option<String> {
    // SAFETY: the handle is closed here, and `length` states the size of the buffer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut buffer = vec![0u16; 32_768];
        let mut length = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        named.ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

/// `FileDescription` of the program's file, in its first language.
pub(super) fn description(process: u32) -> Option<String> {
    description_of(&path_of(process)?)
}

fn description_of(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: the block has the size Windows asked for, and the pointers that `VerQueryValueW`
    // gives point into it, with the stated length.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, block.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| {
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            let name = HSTRING::from(name);
            VerQueryValueW(
                block.as_ptr().cast(),
                PCWSTR(name.as_ptr()),
                &mut data,
                &mut length,
            )
            .as_bool()
            .then_some((data.cast::<u16>().cast_const(), length as usize))
        };
        let (language, bytes) = query("\\VarFileInfo\\Translation")?;
        if bytes < 4 {
            return None;
        }
        let key = format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
            language.read_unaligned(),
            language.add(1).read_unaligned()
        );
        let (text, length) = query(&key)?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_of_windows_has_a_name_and_this_test_is_listed() {
        let root = std::env::var("SystemRoot").unwrap();
        assert!(description_of(&format!("{root}\\System32\\cmd.exe")).is_some());
        assert!(description_of("C:\\no\\such\\file.exe").is_none());
        let own = std::process::id();
        assert!(running().unwrap().iter().any(|p| p.process == own));
        assert!(path_of(own).is_some());
        assert!(!Running::of(own).unwrap().ended());
        let mut short = std::process::Command::new(format!("{root}\\System32\\cmd.exe"))
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        let watched = Running::of(short.id()).unwrap();
        short.wait().unwrap();
        assert!(watched.ended());
    }
}
