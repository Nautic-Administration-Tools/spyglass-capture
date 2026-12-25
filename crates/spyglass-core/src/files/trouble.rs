//! Pretends that a disk is full or slow, for tests only.
use std::{
    fs::File,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

#[derive(Clone, Copy)]
pub enum Trouble {
    Full,
    Slow(Duration),
}

static ALL: Mutex<Vec<(PathBuf, Trouble)>> = Mutex::new(Vec::new());

/// `None` ends the trouble of this folder.
pub fn set(folder: &Path, trouble: Option<Trouble>) {
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|(f, _)| f != folder);
    all.extend(trouble.map(|t| (folder.to_owned(), t)));
}

pub(super) fn meet(folder: &Path, file: &mut File, bytes: &[u8]) -> io::Result<()> {
    let all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    let found = all.iter().find(|(f, _)| f == folder).map(|(_, t)| *t);
    drop(all);
    match found {
        Some(Trouble::Full) => {
            file.write_all(&bytes[..bytes.len() / 2])?;
            Err(ErrorKind::StorageFull.into())
        }
        Some(Trouble::Slow(time)) => {
            std::thread::sleep(time);
            Ok(())
        }
        None => Ok(()),
    }
}
