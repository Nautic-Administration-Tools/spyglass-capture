//! What a forced stop can leave behind: a temporary file, and an empty file that held its name.
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// A name is claimed right after its temporary file is written, or this long after at most.
const CLAIM: Duration = Duration::from_secs(30);

/// Removes temporary files that a crash left in `folder`, and in folders inside it down to `depth`
/// levels. Only files that this module named and that nobody changed for `age` are touched, so the
/// work of a running copy stays. Links are not followed. Returns how many were removed.
pub fn remove_leftovers(folder: &Path, depth: usize, age: Duration) -> usize {
    let mut removed = 0;
    visit(folder, depth, age, &mut |path, _| {
        removed += usize::from(fs::remove_file(path).is_ok());
    });
    removed
}

/// Gives complete pictures among the temporary files a normal name, because the program was stopped
/// between writing and naming them. Call it before `remove_leftovers`. Returns the new names.
pub fn rescue_leftovers(folder: &Path, depth: usize, age: Duration) -> Vec<PathBuf> {
    let mut rescued = Vec::new();
    visit(folder, depth, age, &mut |path, written| {
        let Some(extension) = super::read(path).ok().and_then(|b| complete_picture(&b)) else {
            return;
        };
        let folder = super::folder_of(path);
        let claimed = claimed_name(folder, extension, written);
        let target = claimed.map_or_else(
            || super::reserve(folder, "Recovered capture", extension),
            Ok,
        );
        let Ok(target) = target else { return };
        match super::rename_with_retry(path, &target) {
            Ok(()) => rescued.push(target),
            Err(_) => super::remove_reservation(&target),
        }
    });
    rescued
}

fn visit(folder: &Path, depth: usize, age: Duration, found: &mut dyn FnMut(&Path, SystemTime)) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && depth > 0 {
            visit(&entry.path(), depth - 1, age, found);
        } else if kind.is_file() && entry.file_name().to_str().is_some_and(is_temporary) {
            // A date in the future gives an error and keeps the file.
            let Ok(written) = entry.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if written.elapsed().is_ok_and(|passed| passed >= age) {
                found(&entry.path(), written);
            }
        }
    }
}

/// The empty file that `write_new` made for this temporary file.
fn claimed_name(folder: &Path, extension: &str, written: SystemTime) -> Option<PathBuf> {
    let gap = |entry: &fs::DirEntry| {
        let data = entry.metadata().ok()?;
        let path = entry.path();
        let fits = data.is_file() && data.len() == 0 && path.extension()? == extension;
        let gap = data.modified().ok()?.duration_since(written).ok()?;
        (fits && gap <= CLAIM).then_some((gap, path))
    };
    let entries = fs::read_dir(folder).ok()?.flatten();
    Some(entries.filter_map(|e| gap(&e)).min()?.1)
}

/// The extension, when the file has both the start and the end of a picture.
fn complete_picture(bytes: &[u8]) -> Option<&'static str> {
    let size = |b: &[u8]| Some(u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize + 8);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.ends_with(b"IEND\xae\x42\x60\x82") {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9]) {
        Some("jpg")
    } else if bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(b"WEBP")
        && size(bytes).is_some_and(|s| s <= bytes.len())
    {
        Some("webp")
    } else {
        None
    }
}

/// `.spyglass-<process>-<number>.tmp`, as `write_temporary` makes them.
fn is_temporary(name: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    name.strip_prefix(".spyglass-")
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(process, n)| number(process) && number(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::names;
    use std::fs::File;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n pixels IEND\xae\x42\x60\x82";

    #[test]
    fn a_complete_capture_gets_its_name_back() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let old = SystemTime::now() - Duration::from_secs(3600);
        let make = |name: &str, bytes: &[u8], later: u64| {
            fs::write(at(name), bytes).unwrap();
            let file = File::options().write(true).open(at(name)).unwrap();
            file.set_modified(old + Duration::from_secs(later)).unwrap();
        };
        // Stopped after claiming the name, before giving it to the picture.
        make(".spyglass-7-0.tmp", PNG, 0);
        make("berth 9.png", b"", 1);
        // Stopped before the name was claimed, and halfway through writing.
        make(".spyglass-7-1.tmp", PNG, 600);
        make(".spyglass-7-2.tmp", &PNG[..12], 600);
        // An empty file of somebody else.
        make("empty.png", b"", 2_000);

        let minute = Duration::from_secs(60);
        let mut rescued = rescue_leftovers(dir.path(), 0, minute);
        rescued.sort();
        assert_eq!(rescued, [at("Recovered capture.png"), at("berth 9.png")]);
        assert!(rescued.iter().all(|f| fs::read(f).unwrap() == PNG));
        assert_eq!(fs::read(at("empty.png")).unwrap(), b"");
        assert!(at(".spyglass-7-2.tmp").exists());
        assert!(rescue_leftovers(dir.path(), 0, minute).is_empty());
    }

    #[test]
    fn only_our_own_old_temporary_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("2031-02");
        fs::create_dir_all(deep.join("deeper")).unwrap();
        let day = Duration::from_secs(24 * 3600);
        let make = |path: PathBuf, old: bool| {
            fs::write(&path, b"x").unwrap();
            if old {
                let file = File::options().write(true).open(path).unwrap();
                file.set_modified(std::time::SystemTime::now() - 2 * day)
                    .unwrap();
            }
        };
        make(dir.path().join(".spyglass-12-0.tmp"), true);
        make(deep.join(".spyglass-9-31.tmp"), true);
        let kept = [
            ".spyglass--1.tmp",
            ".spyglass-1-2.tmp.png",
            ".spyglass-1-x.tmp",
            ".spyglass-notes.tmp",
            "a.spyglass-1-2.tmp",
            "photo.png",
        ];
        for name in kept {
            make(dir.path().join(name), true);
        }
        make(dir.path().join(".spyglass-13-0.tmp"), false);
        make(deep.join("deeper").join(".spyglass-1-1.tmp"), true);
        fs::create_dir(dir.path().join(".spyglass-5-5.tmp")).unwrap();

        assert_eq!(remove_leftovers(dir.path(), 1, day), 2);
        let left = names(dir.path());
        assert_eq!(left.len(), kept.len() + 3, "{left:?}");
        assert_eq!(names(&deep), ["deeper"]);
        assert_eq!(names(&deep.join("deeper")).len(), 1);
        assert_eq!(remove_leftovers(&dir.path().join("missing"), 1, day), 0);
    }
}
