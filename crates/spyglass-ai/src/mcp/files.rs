//! Which files and folders an assistant may name. Captures of the history, and what lies in the
//! folders that the user listed. A path and the id of a capture go through the same check. Links and
//! `..` are followed by hand, so that no link leads to another computer before that is allowed.
use spyglass_core::{ai::AiSettings, history::History};
use spyglass_platform::watch::is_network;
use std::path::{Component, Path, PathBuf, Prefix};

const WHERE: &str = "Only captures in the history and files in watched folders or in the folders \
for assistants (Settings > Text and AI > Assistants) can be used.";
const GONE: &str = "The file was moved or deleted.";
/// More links than this after each other go in a circle.
const MOST_LINKS: usize = 32;

/// Why a file cannot be used.
#[derive(Debug, PartialEq)]
pub(crate) enum No {
    Gone,
    Refused(String),
}

impl From<No> for String {
    fn from(no: No) -> Self {
        match no {
            No::Gone => GONE.into(),
            No::Refused(why) => why,
        }
    }
}

fn no(why: impl Into<String>) -> No {
    No::Refused(why.into())
}

/// The folders that the user named.
fn listed(ai: &AiSettings) -> impl Iterator<Item = &PathBuf> {
    ai.watched.iter().chain(&ai.agents.folders)
}

/// By name only, without asking the system. Capitals do not count.
fn is_in(path: &Path, folder: &Path) -> bool {
    let small = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase().replace('/', "\\"));
    let straight = !path.components().any(|c| c == Component::ParentDir);
    straight && small(path).starts_with(small(folder))
}

/// Refuses what must not even be looked at. Asking the system about a network path already talks to
/// the other computer.
fn looks_safe(path: &Path, ai: &AiSettings) -> Result<(), No> {
    if !path.is_absolute() {
        return Err(no("Give the whole path, from the drive on."));
    }
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(..)) {
            return Err(no("Device paths cannot be used."));
        }
    }
    if is_network(path) && !listed(ai).any(|f| is_network(f) && is_in(path, f)) {
        return Err(no(format!("That network path is not listed. {WHERE}")));
    }
    // A colon names a hidden stream inside a file.
    let colon = |c: Component<'_>| match c {
        Component::Normal(name) => name.to_string_lossy().contains(':'),
        _ => false,
    };
    if path.components().any(colon) {
        return Err(no("A name with a colon cannot be used."));
    }
    Ok(())
}

/// Without the long form that Windows gives.
fn plain(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        PathBuf::from(format!("\\\\{rest}"))
    } else if let Some(rest) = text.strip_prefix("\\\\?\\") {
        // The name of a disk without a letter means nothing without its beginning.
        match rest.starts_with("Volume{") {
            true => path,
            false => PathBuf::from(rest),
        }
    } else {
        path
    }
}

fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok().map(plain)
}

/// The path with its first link followed, or `None` when there is no link in it.
fn follow_one(path: &Path) -> Result<Option<PathBuf>, No> {
    let mut parts: Vec<&Path> = path.ancestors().collect();
    parts.reverse();
    // The first one is the drive or the share.
    for part in parts.into_iter().skip(1) {
        let about = std::fs::symlink_metadata(part).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => No::Gone,
            _ => no("That path cannot be looked at."),
        })?;
        if !about.is_symlink() {
            continue;
        }
        let target = std::fs::read_link(part).map_err(|_| no("That link cannot be used."))?;
        let target = plain(target);
        // A disk that hangs in a folder. It is part of this computer.
        if target.to_string_lossy().starts_with("\\\\?\\Volume{") {
            continue;
        }
        let rest = path.strip_prefix(part).expect("one of its ancestors");
        let folder = part.parent().unwrap_or(part);
        let mut next = folder.join(target);
        if !rest.as_os_str().is_empty() {
            next.push(rest);
        }
        return Ok(Some(next));
    }
    Ok(None)
}

/// The real place, and whether a link led there. Every step is checked before it is taken.
fn resolve(path: &Path, ai: &AiSettings) -> Result<(PathBuf, bool), No> {
    let mut path = path.to_path_buf();
    for step in 0..MOST_LINKS {
        looks_safe(&path, ai)?;
        path = std::path::absolute(&path).map_err(|_| no("That path cannot be used."))?;
        match follow_one(&path)? {
            Some(next) => path = next,
            None => return Ok((real(&path).ok_or(No::Gone)?, step > 0)),
        }
    }
    Err(no("That link goes in a circle."))
}

fn in_listed(real_path: &Path, ai: &AiSettings) -> bool {
    let network = is_network(real_path);
    listed(ai)
        // A network folder that does not answer must not hold up the others.
        .filter(|f| is_network(f) == network)
        .filter_map(|f| real(f))
        .any(|folder| real_path.starts_with(folder))
}

/// The one check, for a path and for a capture of the history. A capture must still be in its own
/// place: when a link leads elsewhere, the place where it ends counts. Returns the path to use.
pub(crate) fn readable(path: &Path, ai: &AiSettings, history: &History) -> Result<PathBuf, No> {
    let known = |p: &Path| history.knows(p).unwrap_or(false);
    let (found, linked) = resolve(path, ai)?;
    if !found.is_file() {
        return Err(no("That is not a file."));
    }
    let own = std::path::absolute(path).is_ok_and(|p| known(&p)) || known(path);
    if (own && !linked) || known(&found) || in_listed(&found, ai) {
        // The history knows a capture by the name that it has there.
        return Ok(match own {
            true => path.to_path_buf(),
            false => found,
        });
    }
    let why = match own {
        true => "A link leads from this capture to another place.",
        false => "That file may not be used.",
    };
    Err(no(format!("{why} {WHERE}")))
}

/// A folder inside the listed ones.
pub(crate) fn folder(path: &Path, ai: &AiSettings) -> Result<PathBuf, String> {
    let (found, _) = resolve(path, ai).map_err(|e| match e {
        No::Gone => "There is no such folder.".to_owned(),
        No::Refused(why) => why,
    })?;
    if !found.is_dir() || !in_listed(&found, ai) {
        return Err(format!("That folder may not be used. {WHERE}"));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decided by the name alone, so nothing here asks another computer.
    #[test]
    fn a_network_path_is_refused_by_its_name_also_for_a_capture() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::open(&dir.path().join("history.db")).unwrap();
        let capture = spyglass_core::history::NewEntry {
            path: "\\\\server\\share\\a.png".into(),
            time_ms: 0,
            kind: spyglass_core::history::Kind::Image,
            width: 1,
            height: 1,
            app: String::new(),
            window_title: String::new(),
        };
        history.add(&capture).unwrap();
        let mut ai = AiSettings::default();
        let Err(No::Refused(why)) = readable(&capture.path, &ai, &history) else {
            panic!("it was looked at");
        };
        assert!(why.contains("network"), "{why}");
        ai.agents.folders = vec!["\\\\Server\\Share".into()];
        assert_eq!(looks_safe(&capture.path, &ai), Ok(()));
        for other in [
            "\\\\server\\share2\\a.png",
            "\\\\server\\share\\..\\other\\a.png",
        ] {
            assert!(looks_safe(other.as_ref(), &ai).is_err(), "{other}");
        }
    }

    #[test]
    fn only_listed_folders_and_no_way_around_them() {
        let dir = tempfile::tempdir().unwrap();
        let (inside, outside) = (dir.path().join("in"), dir.path().join("out"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(inside.join("a.txt"), "a").unwrap();
        std::fs::write(outside.join("b.txt"), "b").unwrap();
        let history = History::open(&dir.path().join("history.db")).unwrap();
        let mut ai = AiSettings::default();
        ai.agents.folders = vec![inside.clone()];
        let rights = ai.clone();
        let ok = |p: PathBuf| readable(&p, &rights, &history).is_ok();
        assert!(ok(inside.join("a.txt")));
        assert!(ok(inside.join("..").join("in").join("a.txt")));
        assert!(!ok(outside.join("b.txt")));
        assert!(!ok(inside.join("..").join("out").join("b.txt")));
        assert!(!ok(inside.join("a.txt:stream")));
        assert!(!ok("a.txt".into()));
        for path in [
            "\\\\server\\share\\a.txt",
            "\\\\.\\PhysicalDrive0",
            "\\\\?\\C:\\Windows\\win.ini",
        ] {
            assert!(!ok(path.into()), "{path}");
        }
        assert!(folder(&inside, &ai).is_ok());
        assert!(folder(&outside, &ai).is_err());
        assert!(folder(dir.path(), &ai).is_err());

        // A junction needs no special rights. It must not lead outside.
        let link = inside.join("way out");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output();
        if made.is_ok_and(|o| o.status.success()) {
            assert!(!ok(link.join("b.txt")));
            assert!(folder(&link, &ai).is_err());
            // A capture whose folder became a link: its name in the history does not open the way.
            let capture = spyglass_core::history::NewEntry {
                path: link.join("b.txt"),
                time_ms: 0,
                kind: spyglass_core::history::Kind::Image,
                width: 1,
                height: 1,
                app: String::new(),
                window_title: String::new(),
            };
            history.add(&capture).unwrap();
            assert!(matches!(
                readable(&capture.path, &ai, &history),
                Err(No::Refused(_))
            ));
            // It is allowed when the user listed the place where the link ends.
            ai.agents.folders.push(outside.clone());
            assert_eq!(
                readable(&capture.path, &ai, &history),
                Ok(capture.path.clone())
            );
            std::fs::remove_dir(&link).unwrap();
            assert_eq!(readable(&capture.path, &ai, &history), Err(No::Gone));
        }
    }
}
