//! Moves a file to the recycle bin and never deletes it for good. The shell deletes silently what it
//! cannot recycle, so a watcher stops the work when the shell does not plan to use the bin.
use super::{com::Com, wide};
use crate::RecycleError;
use anyhow::{anyhow, Context, Result};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use windows::core::{implement, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, E_ABORT, MAX_PATH,
};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::Shell::*;

const FIXED_DRIVE: u32 = 3;

pub fn move_to_recycle_bin(path: &Path) -> Result<(), RecycleError> {
    recycle(path).map(drop)
}

/// Returns where the file is now, inside the bin.
fn recycle(path: &Path) -> Result<PathBuf, RecycleError> {
    let failed = RecycleError::Failed;
    let path = std::path::absolute(path)
        .context("This file name cannot be used")
        .map_err(failed)?;
    let about = std::fs::symlink_metadata(&path)
        .context("The file is no longer there")
        .map_err(failed)?;
    if !about.is_file() {
        return Err(failed(anyhow!("Only a file can go to the recycle bin")));
    }
    check_drive(&path, about.len())?;
    // The shell needs its own kind of thread, whatever the caller is.
    let work = std::thread::Builder::new()
        .name("recycle".into())
        .spawn(move || shell_delete(&path));
    let work = work
        .context("The recycle bin could not be opened")
        .map_err(failed)?;
    work.join()
        .unwrap_or_else(|_| Err(failed(anyhow!("The recycle bin stopped unexpectedly"))))
}

fn no(why: &str) -> RecycleError {
    RecycleError::NotPossible(why.to_owned())
}

/// The cases that Windows would answer by deleting the file for good.
fn check_drive(path: &Path, size: u64) -> Result<(), RecycleError> {
    let unknown = || no("Windows cannot tell whether this drive has a recycle bin.");
    let name = wide(&path.to_string_lossy());
    let mut root = [0u16; MAX_PATH as usize + 1];
    // SAFETY: both texts end with a zero, and Windows learns the room in `root`.
    unsafe { GetVolumePathNameW(PCWSTR(name.as_ptr()), &mut root) }.map_err(|_| unknown())?;
    // SAFETY: Windows closed `root` with a zero.
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != FIXED_DRIVE {
        return Err(no(
            "Files on a network drive or a removable drive cannot go to the recycle bin.",
        ));
    }
    let policy = "Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer";
    let off = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|hive| number(hive, policy, "NoRecycleFiles").is_some_and(|v| v != 0));
    let mut volume = [0u16; 50];
    // SAFETY: as above.
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume) }
        .map_err(|_| unknown())?;
    let volume = String::from_utf16_lossy(&volume);
    let id = volume.find('{').zip(volume.find('}'));
    let id = id
        .map(|(from, to)| &volume[from..=to])
        .ok_or_else(unknown)?;
    let bin =
        format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{id}");
    let setting = |name| number(HKEY_CURRENT_USER, &bin, name);
    let megabytes = setting("MaxCapacity");
    allowed(
        off || setting("NukeOnDelete").is_some_and(|v| v != 0),
        megabytes,
        size,
    )
}

/// `megabytes` is the size of the bin. Unknown until the user or Windows used it once.
fn allowed(off: bool, megabytes: Option<u32>, size: u64) -> Result<(), RecycleError> {
    if off {
        return Err(no("The recycle bin is turned off for this drive."));
    }
    if megabytes.is_some_and(|room| size > u64::from(room) << 20) {
        return Err(no("The file is too large for the recycle bin."));
    }
    Ok(())
}

fn number(hive: windows::Win32::System::Registry::HKEY, key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: the flag limits the type to a 32-bit number, and `size` states the room for it.
    let result = unsafe {
        RegGetValueW(
            hive,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    result.is_ok().then_some(value)
}

#[derive(Default)]
struct Seen {
    /// Windows wanted to delete the file for good.
    refused: bool,
    outcome: Option<HRESULT>,
    now_at: Option<PathBuf>,
}

fn shell_delete(path: &Path) -> Result<PathBuf, RecycleError> {
    let text = "The file could not be moved to the recycle bin";
    let seen = Arc::new(Mutex::new(Seen::default()));
    let done = run(path, seen.clone());
    let seen = std::mem::take(&mut *seen.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some(at) = seen.now_at {
        return Ok(at);
    }
    let cannot = seen.refused
        || seen.outcome.is_some_and(|code| {
            [
                COPYENGINE_E_RECYCLE_BIN_NOT_FOUND,
                COPYENGINE_E_RECYCLE_FORCE_NUKE,
                COPYENGINE_E_RECYCLE_PATH_TOO_LONG,
                COPYENGINE_E_RECYCLE_SIZE_TOO_BIG,
                COPYENGINE_E_RECYCLE_UNKNOWN_ERROR,
            ]
            .contains(&code)
        });
    if cannot {
        return Err(no("Windows cannot put this file in the recycle bin."));
    }
    let busy = [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].map(|e| Some(e.to_hresult()));
    if busy.contains(&seen.outcome) || seen.outcome == Some(COPYENGINE_E_SHARING_VIOLATION_SRC) {
        return Err(RecycleError::Failed(anyhow!(
            "The file is open in another program"
        )));
    }
    Err(RecycleError::Failed(match (done, seen.outcome) {
        (Err(e), _) => e.context(text),
        (_, Some(code)) if code.is_err() => anyhow!(windows::core::Error::from(code)).context(text),
        _ => anyhow!(text),
    }))
}

fn run(path: &Path, seen: Arc<Mutex<Seen>>) -> Result<()> {
    // Dropped last.
    let _com = Com::start("the recycle bin")?;
    let name = wide(&path.to_string_lossy());
    let watcher: IFileOperationProgressSink = Watcher(seen).into();
    // SAFETY: `name` ends with a zero and outlives the calls. All objects stay on this thread.
    unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        work.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOF_ALLOWUNDO
                | FOFX_ADDUNDORECORD
                | FOFX_EARLYFAILURE
                | FOF_NO_CONNECTED_ELEMENTS
                | FOF_NOCONFIRMATION
                | FOF_NOERRORUI
                | FOF_SILENT
                // The last safety net: if everything else fails, Windows itself asks.
                | FOF_WANTNUKEWARNING,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
        work.DeleteItem(&item, &watcher)?;
        work.PerformOperations()?;
    }
    Ok(())
}

/// Hears what the shell plans before it touches the file.
#[implement(IFileOperationProgressSink)]
struct Watcher(Arc<Mutex<Seen>>);

impl Watcher_Impl {
    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Done = windows::core::Result<()>;
type Item<'a> = Ref<'a, IShellItem>;

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Watcher_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Item) -> Done {
        // Not set for a file that the bin does not take. An error here stops the work.
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.seen().refused = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Item, outcome: HRESULT, new: Item) -> Done {
        let mut seen = self.seen();
        seen.outcome = Some(outcome);
        if let Some(new) = new.as_ref().filter(|_| outcome.is_ok()) {
            // SAFETY: Windows gives a text that ends with a zero and that we must free.
            seen.now_at = unsafe {
                let text = new.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?;
                let path = text.to_string().map(PathBuf::from);
                CoTaskMemFree(Some(text.0.cast()));
                path.ok()
            };
        }
        Ok(())
    }
    fn StartOperations(&self) -> Done {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Done {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item, _: &PCWSTR) -> Done {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Done {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Done {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Done {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Done {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Done {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item, _: &PCWSTR) -> Done {
        Ok(())
    }
    #[rustfmt::skip]
    fn PostNewItem(&self, _: u32, _: Item, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Item) -> Done {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Done {
        Ok(())
    }
    fn ResetTimer(&self) -> Done {
        Ok(())
    }
    fn PauseTimer(&self) -> Done {
        Ok(())
    }
    fn ResumeTimer(&self) -> Done {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn a_bin_that_is_off_or_too_small_is_refused() {
        assert!(allowed(false, None, u64::MAX).is_ok());
        assert!(allowed(false, Some(1), 1 << 20).is_ok());
        for refused in [
            allowed(true, None, 1),
            allowed(false, Some(1), (1 << 20) + 1),
        ] {
            assert!(matches!(refused, Err(RecycleError::NotPossible(_))));
        }
    }

    #[test]
    fn a_missing_file_and_a_folder_are_failures_and_not_a_reason_to_delete() {
        let folder = tempfile::tempdir().unwrap();
        for path in [folder.path().join("gone.txt"), folder.path().into()] {
            let error = move_to_recycle_bin(&path).unwrap_err();
            assert!(matches!(error, RecycleError::Failed(_)), "{error}");
        }
        assert!(folder.path().is_dir());
    }

    #[test]
    fn a_network_name_is_refused_before_the_shell_hears_of_it() {
        let path = Path::new(r"\\localhost\spyglass-test-no-such-share\a.txt");
        let refused = check_drive(path, 1);
        assert!(matches!(refused, Err(RecycleError::NotPossible(_))));
    }

    #[test]
    fn the_watcher_stops_a_delete_for_good() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let watcher: IFileOperationProgressSink = Watcher(seen.clone()).into();
        let recycles = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
        // SAFETY: the watcher does not look at the item.
        unsafe {
            assert!(watcher.PreDeleteItem(recycles, None::<&IShellItem>).is_ok());
            assert!(!seen.lock().unwrap().refused);
            let stopped = watcher.PreDeleteItem(0, None::<&IShellItem>);
            assert_eq!(stopped.unwrap_err().code(), E_ABORT);
        }
        assert!(seen.lock().unwrap().refused);
    }

    #[test]
    fn a_file_in_use_stays() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("spyglass-test-in-use.txt");
        std::fs::write(&path, "test").unwrap();
        let mut only_us = std::fs::OpenOptions::new();
        let held = only_us.read(true).share_mode(0).open(&path).unwrap();
        let error = move_to_recycle_bin(&path).unwrap_err();
        assert!(matches!(error, RecycleError::Failed(_)));
        assert!(error.to_string().contains("another program"), "{error}");
        drop(held);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "test");
    }

    /// Follows the one file by the place that Windows reports, and touches nothing else in the bin.
    #[test]
    #[ignore = "puts one test file in the user's recycle bin and takes it out again"]
    fn a_file_goes_to_the_bin_and_comes_back() {
        let folder = tempfile::tempdir().unwrap();
        let name = format!("spyglass-test-{}.txt", std::process::id());
        let (path, content) = (folder.path().join(&name), format!("content of {name}"));
        std::fs::write(&path, &content).unwrap();
        let now_at = recycle(&path).unwrap();
        assert!(!path.exists());
        let inside = now_at.to_string_lossy().to_lowercase();
        assert!(inside.contains("$recycle.bin"));
        assert_eq!(std::fs::read_to_string(&now_at).unwrap(), content);
        // Windows keeps the old name in a second file: $Rabc.txt goes with $Iabc.txt.
        let own = now_at.file_name().unwrap().to_str().unwrap();
        let note = now_at.with_file_name(own.replacen("$R", "$I", 1));
        assert_ne!(note, now_at);
        let old_name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let kept = std::fs::read(&note).unwrap();
        assert!(kept.windows(old_name.len()).any(|part| part == old_name));
        std::fs::rename(&now_at, &path).unwrap();
        std::fs::remove_file(&note).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        assert!(!now_at.exists() && !note.exists());
    }
}
