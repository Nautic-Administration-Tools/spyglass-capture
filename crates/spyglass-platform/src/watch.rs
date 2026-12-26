//! Says when something changed in a folder, and nothing more: whoever listens looks at the files.
//! One sleeping thread serves all folders of this computer and one more each network share, so it
//! takes no processor time while nothing changes.
#[cfg(not(windows))]
use std::io;
use std::{path::PathBuf, time::Duration};

#[cfg(windows)]
pub use crate::windows::watch::Watch;

/// Whether a path leads to another computer, also through the letter of a drive. Told by its name:
/// the other computer is not asked.
pub fn is_network(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    return crate::windows::watch::share_of(path).is_some();
    #[cfg(not(windows))]
    return path.to_string_lossy().starts_with("//");
}

/// A folder is reported after it was quiet for `quiet`. Only its own files count, not those in
/// folders inside it. One that is not there, such as a USB drive, is looked for again later.
#[derive(Clone, Debug)]
pub struct Folder {
    pub path: PathBuf,
    pub quiet: Duration,
}

/// Watching ends when this is dropped.
#[cfg(not(windows))]
pub struct Watch;

#[cfg(not(windows))]
impl Watch {
    pub fn start(
        _folders: Vec<Folder>,
        _changed: impl FnMut(&std::path::Path) + Send + 'static,
    ) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::windows::watch::{share_of, Ways};
    use std::{fs, path::Path, sync::mpsc, time::Instant};

    #[test]
    fn a_change_is_told_once_after_the_folder_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let (here, later) = (dir.path().join("here"), dir.path().join("later"));
        fs::create_dir(&here).unwrap();
        let quiet = Duration::from_millis(300);
        let folders = [&here, &later].map(|path| Folder {
            path: path.clone(),
            quiet,
        });
        let (send, heard) = mpsc::channel();
        let ways = Ways {
            retry: Duration::from_millis(100),
            ..Ways::default()
        };
        let watch = Watch::with(folders.into(), ways, move |p| {
            let _ = send.send(p.to_path_buf());
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            here,
            "for what was there"
        );
        std::thread::sleep(quiet);
        assert!(heard.try_recv().is_err(), "nothing changed yet");
        for n in 0..3 {
            fs::write(here.join(format!("{n}.txt")), b"x").unwrap();
        }
        assert_eq!(heard.recv_timeout(wait).unwrap(), here);
        assert!(heard.recv_timeout(quiet * 3).is_err(), "once");

        // A folder that comes is told, and so are changes in it.
        fs::create_dir(&later).unwrap();
        assert_eq!(heard.recv_timeout(wait).unwrap(), later);
        fs::write(later.join("a.txt"), b"x").unwrap();
        assert_eq!(heard.recv_timeout(wait).unwrap(), later);

        // One that goes is not an error, and it is found again.
        fs::remove_dir_all(&later).unwrap();
        while heard.recv_timeout(quiet * 4).is_ok() {}
        fs::create_dir(&later).unwrap();
        assert_eq!(heard.recv_timeout(wait).unwrap(), later);
        drop(watch);
        assert!(heard.recv_timeout(wait).is_err());
    }

    #[test]
    fn a_share_that_does_not_answer_stops_no_other_folder() {
        fn made_up_share(path: &Path) -> Option<String> {
            let name = path.file_name()?.to_str()?;
            name.starts_with("share").then(|| name.to_owned())
        }
        fn stuck(path: &Path) -> Option<isize> {
            if path.ends_with("share stuck") {
                std::thread::sleep(Duration::from_secs(5));
                return None;
            }
            (Ways::default().open)(path)
        }
        let dir = tempfile::tempdir().unwrap();
        let folders = ["share stuck", "here", "share works"].map(|name| {
            let path = dir.path().join(name);
            fs::create_dir(&path).unwrap();
            Folder {
                path,
                quiet: Duration::from_millis(50),
            }
        });
        let ways = Ways {
            share_of: made_up_share,
            open: stuck,
            ..Ways::default()
        };
        let (send, heard) = mpsc::channel();
        let start = Instant::now();
        let _watch = Watch::with(folders.to_vec(), ways, move |p| {
            let _ = send.send(p.to_path_buf());
        })
        .unwrap();
        let mut told: Vec<_> = (0..2)
            .map(|_| heard.recv_timeout(Duration::from_secs(4)).unwrap())
            .collect();
        told.sort();
        assert_eq!(told, [folders[1].path.clone(), folders[2].path.clone()]);
        fs::write(folders[1].path.join("a.txt"), "x").unwrap();
        let next = heard.recv_timeout(Duration::from_secs(4)).unwrap();
        assert_eq!(next, folders[1].path);
        assert!(start.elapsed() < Duration::from_secs(5), "it waited");
    }

    #[test]
    fn more_folders_than_windows_waits_for_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let folders: Vec<_> = (0..130)
            .map(|n| Folder {
                path: dir.path().join(format!("{n:03}")),
                quiet: Duration::from_millis(20),
            })
            .collect();
        for folder in &folders {
            fs::create_dir(&folder.path).unwrap();
        }
        let (send, heard) = mpsc::channel();
        let _watch = Watch::start(folders.clone(), move |p| {
            let _ = send.send(p.to_path_buf());
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        for _ in &folders {
            heard.recv_timeout(wait).unwrap();
        }
        for n in [0, 62, 63, 129] {
            fs::write(folders[n].path.join("a.txt"), "x").unwrap();
            assert_eq!(heard.recv_timeout(wait).unwrap(), folders[n].path);
            // One file can be told twice, when its size comes later.
            while heard.recv_timeout(Duration::from_millis(100)).is_ok() {}
        }
    }

    #[test]
    fn a_share_is_known_by_its_name() {
        let share = |path: &str| share_of(Path::new(path));
        assert_eq!(share("\\\\Server\\Notes\\in"), share("\\\\server\\notes"));
        assert!(share("\\\\?\\UNC\\server\\notes").is_some());
        assert_ne!(share("\\\\server\\notes"), share("\\\\server\\other"));
        assert!(!is_network(&std::env::temp_dir()));
    }
}
