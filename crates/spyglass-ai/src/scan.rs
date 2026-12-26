//! Looks for new files in folders with rules. The tray program starts this when something changed; it
//! ends by itself. What was done is remembered, so nothing depends on notices of the system.
use crate::kind;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use spyglass_core::{
    ai::{output::is_ours, rules::Rules, Asked, Queue, State, TextLevel, Want, Work},
    files,
    paths::Paths,
    settings::Settings,
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

/// A file is complete when nothing changed for this time and nobody writes it.
const QUIET: Duration = Duration::from_secs(3);
/// A large copy over a slow network. The next notice starts a new look.
const LONGEST: Duration = Duration::from_secs(1800);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    bytes: u64,
    changed_ms: u64,
}

/// `scan FOLDER...`. `--skip` before the folders only remembers the files that are there, and `--again`
/// forgets what was done, so that all files are converted once more.
pub fn run(paths: &Paths, arguments: &[OsString]) -> Result<()> {
    let settings = Settings::load(&paths.settings_file())
        .unwrap_or_default()
        .ai;
    let (mut skip, mut again) = (false, false);
    let mut added = false;
    for argument in arguments {
        match argument.to_str() {
            Some("--skip") => skip = true,
            Some("--again") => again = true,
            _ => {
                let folder = std::path::absolute(Path::new(argument))?;
                // A file with rules can come along with a download, so it starts nothing by itself.
                let watched = settings.watched.iter().any(|w| same(w, &folder));
                if watched || skip {
                    added |= Folder::new(paths, folder).look(skip, again)?;
                }
            }
        }
    }
    if added {
        spyglass_platform::work::start_ai_work()?;
    }
    Ok(())
}

fn same(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    plain(a).trim_end_matches('\\') == plain(b).trim_end_matches('\\')
}

struct Folder {
    folder: PathBuf,
    queue: Queue,
    /// What was done already, by file name.
    list: PathBuf,
}

impl Folder {
    fn new(paths: &Paths, folder: PathBuf) -> Self {
        use sha2::{Digest, Sha256};
        let name = folder.to_string_lossy().to_lowercase();
        let number = &crate::download::hex(&Sha256::digest(name.as_bytes()))[..16];
        let list = paths.ai().join("seen").join(format!("{number}.json"));
        Self {
            folder,
            queue: Queue::new(paths.ai()),
            list,
        }
    }

    /// Returns whether there is new work.
    fn look(&self, skip: bool, again: bool) -> Result<bool> {
        let notice = self.list.with_extension("again");
        // Whoever is busy with this folder has to do it in the way that was asked for here.
        if again || !notice.exists() {
            files::write_atomic(&notice, if again { b"all" } else { b"" })?;
        }
        let lock = self.list.with_extension("lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock)?;
        let mut added = false;
        if skip {
            // The user wants to know that the files of now are left alone, so this one waits.
            lock.lock()?;
            let _ = fs::remove_file(&notice);
            return self.once(true);
        }
        // Another look at the same folder is busy: it sees the notice and starts over.
        while notice.exists() && lock.try_lock().is_ok() {
            let again = fs::read(&notice).is_ok_and(|text| !text.is_empty());
            let _ = fs::remove_file(&notice);
            if again {
                let _ = fs::remove_file(&self.list);
            }
            added |= self.once(false)?;
            lock.unlock()?;
        }
        Ok(added)
    }

    fn once(&self, skip: bool) -> Result<bool> {
        let rules = match Rules::load(&self.folder) {
            Ok(rules) => rules,
            Err(_) if skip => Rules {
                files: vec!["*".into()],
                ..Default::default()
            },
            Err(problem) => {
                self.tell(&problem)?;
                return Ok(false);
            }
        };
        let text = fs::read(&self.list).unwrap_or_default();
        let mut done: BTreeMap<String, Mark> = serde_json::from_slice(&text).unwrap_or_default();
        if skip {
            // A folder that cannot be read now would look empty, and all its files new later.
            for item in fs::read_dir(&self.folder)? {
                item?.metadata()?;
            }
        }
        let start = Instant::now();
        let mut added = false;
        loop {
            let before = self.present(&rules);
            done.retain(|name, _| before.contains_key(name));
            let new: Vec<_> = before
                .iter()
                .filter(|(n, mark)| done.get(*n) != Some(mark))
                .collect();
            if new.is_empty() {
                break;
            }
            if skip {
                done.extend(before);
                self.remember(&done)?;
                break;
            }
            thread::sleep(QUIET);
            let after = self.present(&rules);
            for (name, mark) in new {
                let path = self.folder.join(name);
                if after.get(name) != Some(mark) || !is_finished(&path) {
                    continue;
                }
                if !is_ours(&path) {
                    if let Some(work) = self.work(&path, &rules) {
                        self.queue.add(work)?;
                        added = true;
                    }
                }
                done.insert(name.clone(), *mark);
                self.remember(&done)?;
            }
            if start.elapsed() > LONGEST {
                break;
            }
        }
        self.remember(&done)?;
        Ok(added)
    }

    fn remember(&self, done: &BTreeMap<String, Mark>) -> Result<()> {
        Ok(files::write_atomic(&self.list, &serde_json::to_vec(done)?)?)
    }

    /// Files that fit the rules, are here, and are no link to another place.
    fn present(&self, rules: &Rules) -> BTreeMap<String, Mark> {
        let items = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        items
            .filter_map(|item| {
                let name = item.file_name().into_string().ok()?;
                let data = item.metadata().ok()?;
                if !data.is_file() || !is_here(&data) || !rules.take(&name) {
                    return None;
                }
                let since = data.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
                let mark = Mark {
                    bytes: data.len(),
                    changed_ms: since.as_millis() as u64,
                };
                (mark.bytes > 0).then_some((name, mark))
            })
            .collect()
    }

    fn work(&self, path: &Path, rules: &Rules) -> Option<Work> {
        let kind = kind::of(path)?;
        let mut want = match kind.is_heard() {
            true => vec![Want::Transcript],
            false => vec![Want::Text],
        };
        if rules.describe && !kind.is_heard() {
            want.push(Want::Describe);
        }
        Some(Work {
            file: path.to_path_buf(),
            want,
            asked: Asked::Automatic,
            rules: Some(self.folder.clone()),
            text_level: Some(rules.text).filter(|l| *l == TextLevel::Careful),
            in_history: true,
            ..Default::default()
        })
    }

    /// Shows a problem with the rules in the list of work, once.
    fn tell(&self, problem: &str) -> Result<()> {
        let known = self.queue.list(State::Failed);
        if known.iter().any(|j| j.problem.as_deref() == Some(problem)) || !self.folder.is_dir() {
            return Ok(());
        }
        let file = self.folder.join(spyglass_core::ai::rules::FILE);
        let id = self.queue.add(Work {
            file,
            asked: Asked::Automatic,
            ..Default::default()
        })?;
        if let Some(job) = self.queue.claim(&id)? {
            self.queue.fail(job, problem)?;
        }
        Ok(())
    }
}

/// Not a link, and not a file that is only online: opening it would download it.
fn is_here(data: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE: u32 = 0x400;
        const OFFLINE: u32 = 0x1000;
        const ONLINE_ONLY: u32 = 0x40_0000 | 0x4_0000;
        const HIDDEN: u32 = 0x2;
        let flags = data.file_attributes();
        let away = flags & (OFFLINE | ONLINE_ONLY) != 0;
        // A synchronised file that is here carries the mark of its service as well.
        let link = flags & REPARSE != 0 && data.file_type().is_symlink();
        !away && !link && flags & HIDDEN == 0
    }
    #[cfg(not(windows))]
    data.is_file()
}

/// Nobody has it open for writing.
fn is_finished(path: &Path) -> bool {
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OTHERS_MAY_READ: u32 = 1;
        open.share_mode(OTHERS_MAY_READ);
    }
    open.open(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::paths::Places;

    fn setup() -> (tempfile::TempDir, Folder) {
        let root = tempfile::tempdir().unwrap();
        let data = Some(root.path().join("data"));
        let paths = Paths::choose(&Places {
            forced_data: data,
            ..Default::default()
        })
        .unwrap();
        let folder = root.path().join("in");
        fs::create_dir(&folder).unwrap();
        Rules {
            files: vec!["*.png".into()],
            ..Default::default()
        }
        .save(&folder)
        .unwrap();
        (root, Folder::new(&paths, folder))
    }

    #[test]
    fn a_new_file_is_done_once_and_a_changed_one_again() {
        let (_root, folder) = setup();
        fs::write(folder.folder.join("a.png"), b"one").unwrap();
        fs::write(folder.folder.join("b.txt"), b"other").unwrap();
        fs::write(folder.folder.join("c.png"), "made_by: Spyglass Capture").unwrap();
        assert!(folder.look(false, false).unwrap());
        let jobs = folder.queue.list(State::Waiting);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].work.asked, Asked::Automatic);
        folder.queue.cancel(&jobs[0].id).unwrap();
        assert!(!folder.look(false, false).unwrap());
        fs::write(folder.folder.join("a.png"), b"longer").unwrap();
        assert!(folder.look(false, false).unwrap());
        assert!(folder.look(false, true).unwrap(), "asked to do all again");
    }

    #[test]
    fn files_that_were_there_can_be_skipped_and_a_mistake_is_told_once() {
        let (_root, folder) = setup();
        fs::write(folder.folder.join("a.png"), b"one").unwrap();
        assert!(!folder.look(true, false).unwrap() && !folder.look(false, false).unwrap());
        fs::write(
            folder.folder.join(spyglass_core::ai::rules::FILE),
            "output = 5",
        )
        .unwrap();
        folder.look(false, false).unwrap();
        folder.look(false, false).unwrap();
        assert_eq!(folder.queue.list(State::Failed).len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_is_still_written_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        let writing = File::create(&path).unwrap();
        assert!(!is_finished(&path));
        drop(writing);
        assert!(is_finished(&path));
    }
}
