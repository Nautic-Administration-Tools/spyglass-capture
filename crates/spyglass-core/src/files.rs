//! Safe file writing: a reader sees the old file or the new one, never half of one.
mod leftovers;
#[cfg(test)]
pub(crate) mod trouble;
pub use leftovers::{remove_leftovers, rescue_leftovers};

use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const RENAME_TRIES: u32 = 8;
const MAX_NUMBER: u32 = 100_000;

/// Replaces `path` in one step. On failure the old file is still there and unchanged.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = folder_of(path);
    fs::create_dir_all(folder)?;
    let temporary = write_temporary(folder, bytes)?;
    replace(&temporary, path)
}

/// As `write_atomic`, for a file that other users of this computer must not read. On Windows the user
/// folder already sees to that.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = folder_of(path);
    fs::create_dir_all(folder)?;
    let temporary = write_temporary_as(folder, bytes, true)?;
    replace(&temporary, path)
}

/// Writes a file that did not exist before. When `stem.extension` is taken, tries `stem (2)`,
/// `stem (3)` and so on. Returns the path used.
pub fn write_new(folder: &Path, stem: &str, extension: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let temporary = write_temporary(folder, bytes)?;
    let target = match reserve(folder, stem, extension) {
        Ok(target) => target,
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
    };
    if let Err(error) = replace(&temporary, &target) {
        remove_reservation(&target);
        return Err(error);
    }
    Ok(target)
}

/// Gives a finished file the name `stem.extension` in `folder`, or `stem (2)` and so on. The
/// temporary file stays when this fails, so nothing is lost. Returns the path used.
pub fn name_new(
    temporary: &Path,
    folder: &Path,
    stem: &str,
    extension: &str,
) -> io::Result<PathBuf> {
    let target = reserve(folder, stem, extension)?;
    if let Err(error) = rename_with_retry(temporary, &target) {
        remove_reservation(&target);
        return Err(error);
    }
    Ok(target)
}

/// Renames an unreadable file to `name.unreadable.ext`, so a new one can be started and the old
/// one can still be repaired. Never replaces an earlier backup. Returns the backup's path.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    // Checked first, so a missing file does not leave an empty backup.
    fs::symlink_metadata(path)?;
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let stem = format!("{}.unreadable", part(path.file_stem()));
    let target = reserve(folder_of(path), &stem, &part(path.extension()))?;
    if let Err(error) = rename_with_retry(path, &target) {
        remove_reservation(&target);
        return Err(error);
    }
    Ok(target)
}

fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Claims an unused name by creating an empty file, so two writers never pick the same one.
fn reserve(folder: &Path, stem: &str, extension: &str) -> io::Result<PathBuf> {
    let dot = if extension.is_empty() { "" } else { "." };
    for number in 1..MAX_NUMBER {
        let name = match number {
            1 => format!("{stem}{dot}{extension}"),
            n => format!("{stem} ({n}){dot}{extension}"),
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            // Windows reports "access denied" for a folder that already has this name.
            Err(_) if path.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "Too many files with the same name",
    ))
}

fn remove_reservation(path: &Path) {
    if fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = fs::remove_file(path);
    }
}

fn write_temporary(folder: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    write_temporary_as(folder, bytes, false)
}

fn write_temporary_as(folder: &Path, bytes: &[u8], private: bool) -> io::Result<PathBuf> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".spyglass-{}-{n}.tmp", std::process::id()));
        let mut file = match options.open(&path) {
            Ok(file) => file,
            // Left by an earlier program with the same process number.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = write_all(&mut file, folder, bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = written {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
}

#[cfg(not(test))]
fn write_all(file: &mut File, _folder: &Path, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)
}

/// Tests can fill the disk or make it slow.
#[cfg(test)]
fn write_all(file: &mut File, folder: &Path, bytes: &[u8]) -> io::Result<()> {
    trouble::meet(folder, file, bytes)?;
    file.write_all(bytes)
}

fn replace(temporary: &Path, target: &Path) -> io::Result<()> {
    if let Err(error) = rename_with_retry(temporary, target) {
        let _ = fs::remove_file(temporary);
        return Err(error);
    }
    // Makes the rename itself durable. Windows cannot open a folder this way and does not need it.
    if let Ok(folder) = File::open(folder_of(target)) {
        let _ = folder.sync_all();
    }
    Ok(())
}

/// Reads a whole file, also when a virus scanner or sync client holds it for a moment.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    with_retry(|| fs::read(path))
}

/// Why writing failed, in the words of the user. `None` when only the error code tells.
pub fn reason(error: &io::Error) -> Option<&'static str> {
    Some(match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "The disk is full",
        ErrorKind::ReadOnlyFilesystem => "The disk is read-only",
        ErrorKind::PermissionDenied => "Writing there is not allowed",
        ErrorKind::NotFound => "The folder or drive is not there",
        ErrorKind::TimedOut => "The drive does not answer",
        _ => return None,
    })
}

/// Renames a file or folder that another program may hold for a moment.
pub fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    with_retry(|| fs::rename(from, to))
}

/// A virus scanner or sync client can hold a file for a moment, so short failures are retried.
fn with_retry<T>(work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    loop {
        match work() {
            Err(e) if tries < RENAME_TRIES && is_busy(&e) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(10 * u64::from(tries)));
            }
            other => return other,
        }
    }
}

fn is_busy(error: &io::Error) -> bool {
    // 32 and 33 are the Windows codes for a file in use by another program.
    error.kind() == ErrorKind::PermissionDenied
        || (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn new_files_get_a_number_and_leave_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("a (2).png")).unwrap();
        for text in ["one", "two"] {
            write_new(dir.path(), "a", "png", text.as_bytes()).unwrap();
        }
        assert_eq!(names(dir.path()), ["a (2).png", "a (3).png", "a.png"]);
        assert_eq!(fs::read(dir.path().join("a.png")).unwrap(), b"one");
        assert_eq!(fs::read(dir.path().join("a (3).png")).unwrap(), b"two");
    }

    #[test]
    fn writers_at_the_same_time_never_share_a_name() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|s| {
            for i in 0..8u8 {
                let folder = dir.path();
                s.spawn(move || {
                    for _ in 0..5 {
                        write_new(folder, "shot", "png", &[i; 100]).unwrap();
                    }
                });
            }
        });
        let all = names(dir.path());
        assert_eq!(all.len(), 40);
        for name in all {
            let bytes = fs::read(dir.path().join(name)).unwrap();
            assert!(bytes.len() == 100 && bytes.iter().all(|b| *b == bytes[0]));
        }
    }

    #[test]
    fn a_failed_replace_keeps_the_target_and_removes_the_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("settings.json");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("inside"), b"x").unwrap();
        assert!(write_atomic(&target, b"new").is_err());
        assert_eq!(names(dir.path()), ["settings.json"]);
    }

    #[test]
    fn setting_aside_keeps_every_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        for text in ["first", "second"] {
            fs::write(&file, text).unwrap();
            set_aside(&file).unwrap();
        }
        assert!(set_aside(&file).is_err());
        assert_eq!(
            names(dir.path()),
            ["settings.unreadable (2).json", "settings.unreadable.json"]
        );
    }
}
