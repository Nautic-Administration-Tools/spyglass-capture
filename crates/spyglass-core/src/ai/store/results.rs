//! What came out. The files are the truth; the history database holds only an index of them.
use super::{is_id, new_id, read, read_all};
use crate::{ai::result::Result, files};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct ResultStore {
    folder: PathBuf,
}

impl ResultStore {
    /// `folder` is `Paths::ai`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join("results").join(format!("{id}.json"))
    }

    pub fn get(&self, id: &str) -> Option<Result> {
        is_id(id).then(|| read(&self.file(id))).flatten()
    }

    /// Reads every file, so use it only to build the index again.
    pub fn all(&self) -> Vec<Result> {
        read_all(&self.folder.join("results"))
    }

    /// The result of an original file.
    pub fn of(&self, original: &Path) -> Option<Result> {
        let id = fs::read_to_string(self.path_file(original)).ok()?;
        self.get(id.trim()).filter(|r| same(&r.original, original))
    }

    /// Finds the result by the place of its original. Two paths with the same number are kept apart
    /// by the check in `of`.
    fn path_file(&self, original: &Path) -> PathBuf {
        let name = original.to_string_lossy().to_lowercase().replace('/', "\\");
        let mix = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        let number = name.bytes().fold(0xcbf2_9ce4_8422_2325, mix);
        self.folder.join("paths").join(format!("{number:016x}"))
    }

    /// The result of this file, or a new one.
    pub fn add(&self, original: &Path) -> io::Result<Result> {
        self.about(original, "")
    }

    /// The same for what the file holds now. When another file has taken its place, the old result
    /// stays on the disk and the new file starts without its corrections.
    pub fn about(&self, original: &Path, sha256: &str) -> io::Result<Result> {
        let _lock = self.lock()?;
        // Somebody may have made one while the file was read.
        if let Some(result) = self.of(original).filter(|r| r.is_about(sha256)) {
            return Ok(result);
        }
        let result = Result {
            version: crate::ai::result::VERSION,
            id: new_id(),
            original: original.to_path_buf(),
            ..Default::default()
        };
        self.write(&result, true)?;
        Ok(result)
    }

    /// The only way to change a result: it is read again while no other program can change it.
    /// Returns it as it is now. A `NotFound` means that it was deleted.
    pub fn change(&self, id: &str, change: impl FnOnce(&mut Result)) -> io::Result<Result> {
        let _lock = self.lock()?;
        let mut result = self.get(id).ok_or(ErrorKind::NotFound)?;
        change(&mut result);
        result.id = id.to_owned();
        result.revision += 1;
        // A late change of an older result does not bring that back.
        let newer = self.of(&result.original).filter(|r| r.id > result.id);
        self.write(&result, newer.is_none())?;
        Ok(result)
    }

    /// Whether another file has taken the place of the one that this is about.
    pub fn is_past(&self, result: &Result) -> bool {
        self.of(&result.original).is_some_and(|r| r.id != result.id)
    }

    fn lock(&self) -> io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join("results.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn write(&self, result: &Result, is_current: bool) -> io::Result<()> {
        files::write_atomic(&self.file(&result.id), &serde_json::to_vec_pretty(result)?)?;
        if is_current {
            files::write_atomic(&self.path_file(&result.original), result.id.as_bytes())?;
        }
        files::write_atomic(&self.changed().join(&result.id), b"")
    }

    /// Deletes what was read, never the original or the files for other programs.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        let _lock = self.lock()?;
        let Some(result) = self.get(id) else {
            return Ok(());
        };
        fs::remove_file(self.file(id))?;
        // The file can have a newer result by now.
        if self.of(&result.original).is_none() {
            let _ = fs::remove_file(self.path_file(&result.original));
        }
        files::write_atomic(&self.changed().join(id), b"")
    }

    /// Deletes all that was read of these files, also of what they held earlier.
    pub fn forget(&self, originals: &[PathBuf]) -> io::Result<()> {
        if originals.is_empty() {
            return Ok(());
        }
        let gone: HashSet<String> = originals.iter().map(|p| plain(p)).collect();
        let theirs = self.all().into_iter();
        let mut theirs = theirs.filter(|r| gone.contains(&plain(&r.original)));
        theirs.try_for_each(|r| self.delete(&r.id))
    }

    fn changed(&self) -> PathBuf {
        self.folder.join("changed")
    }

    /// Ids of results that changed since the index was made. Cheap when there is nothing.
    pub fn news(&self) -> Vec<String> {
        let items = fs::read_dir(self.changed()).into_iter().flatten().flatten();
        let names = items.filter_map(|f| f.file_name().into_string().ok());
        names.filter(|n| is_id(n)).collect()
    }

    /// Call this before the result is read, so a change that comes later is seen again.
    pub fn seen(&self, id: &str) {
        let _ = fs::remove_file(self.changed().join(id));
    }

    /// The index could not take it over, so it has to be tried again.
    pub fn not_seen(&self, id: &str) {
        let _ = files::write_atomic(&self.changed().join(id), b"");
    }
}

fn plain(path: &Path) -> String {
    path.to_string_lossy().to_lowercase().replace('/', "\\")
}

fn same(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
}
