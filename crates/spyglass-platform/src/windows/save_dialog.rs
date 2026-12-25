//! The file dialog of Windows. It loads dozens of parts of Explorer that stay in memory, so run it in
//! a program that ends afterwards.
use super::{com::Com, wide, PhysicalPixels};
use crate::SaveRequest;
use anyhow::{Context, Result};
use std::path::PathBuf;
use windows::core::{w, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, POINT};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, FOS_DONTADDTORECENT,
    FOS_FORCEFILESYSTEM, FOS_NOREADONLYRETURN, FOS_OVERWRITEPROMPT, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetCursorPos, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// An invisible window at the pointer that owns the dialog. It puts the dialog on the monitor the
/// user works on, and above other windows, also when Windows refuses to give it the keyboard.
struct Owner(HWND);

impl Owner {
    fn new() -> Result<Self> {
        let mut at = POINT::default();
        // SAFETY: "STATIC" is a system class, and `at` is valid for the call.
        let window = unsafe {
            let _ = GetCursorPos(&mut at);
            let (style, name) = (WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("Spyglass Capture"));
            let class = w!("STATIC");
            CreateWindowExW(
                style, class, name, WS_POPUP, at.x, at.y, 0, 0, None, None, None, None,
            )?
        };
        Ok(Self(window))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: created on this thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// `None` when the user closed the dialog. Windows itself asks before a file is replaced, and
/// remembers the last folder. Blocks until the user is done.
pub fn ask_save_path(request: &SaveRequest) -> Result<Option<PathBuf>> {
    let _pixels = PhysicalPixels::enter();
    // Dropped last: the dialog must be released before COM ends.
    let _com = Com::start("the file dialog")?;
    let owner = Owner::new()?;
    let failed = "Windows could not show the file dialog";
    let text: Vec<(Vec<u16>, Vec<u16>)> = request
        .kinds
        .iter()
        .map(|(label, extension)| (wide(label), wide(&format!("*.{extension}"))))
        .collect();
    let kinds: Vec<COMDLG_FILTERSPEC> = text
        .iter()
        .map(|(label, pattern)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(label.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        })
        .collect();
    let title = wide(&request.title);
    let name = wide(&request.name);
    let extension = request.kinds.get(request.kind).map_or("", |k| &k.1);
    let extension = wide(extension);
    let folder = wide(&request.folder.to_string_lossy());

    // SAFETY: every text and list above outlives the dialog, and ends with a zero.
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).context(failed)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(
            options
                | FOS_FORCEFILESYSTEM
                | FOS_OVERWRITEPROMPT
                | FOS_NOREADONLYRETURN
                | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(PCWSTR(title.as_ptr()))?;
        dialog.SetFileTypes(&kinds)?;
        dialog.SetFileTypeIndex(request.kind as u32 + 1)?;
        dialog.SetDefaultExtension(PCWSTR(extension.as_ptr()))?;
        dialog.SetFileName(PCWSTR(name.as_ptr()))?;
        // A folder that does not exist yet: Windows starts at its own default.
        if let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(folder.as_ptr()), None)
        {
            let _ = dialog.SetDefaultFolder(&item);
        }
        match dialog.Show(Some(owner.0)) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            other => other.context(failed)?,
        }
        let path: PWSTR = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chosen = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(
            chosen
                .context("Windows gave an unreadable file name")?
                .into(),
        ))
    }
}
