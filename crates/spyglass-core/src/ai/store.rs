//! Jobs and results on the disk. Each is one file, so a crash loses at most what was being done.
mod queue;
mod results;

pub use queue::{Lock, Queue};
pub use results::ResultStore;

use std::{
    collections::hash_map::RandomState,
    fs,
    hash::{BuildHasher, Hasher},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |t| i64::try_from(t.as_millis()).unwrap_or(i64::MAX))
}

/// Sorts by time.
fn new_id() -> String {
    let random = RandomState::new().build_hasher().finish() as u32;
    format!("{:013}-{random:08x}", now_ms().max(0))
}

/// An id comes from agents and other programs too, and becomes a file name.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// All that can be read, oldest first. Damaged files stay where they are.
fn read_all<T: serde::de::DeserializeOwned>(folder: &Path) -> Vec<T> {
    let mut paths: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| item.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths.iter().filter_map(|path| read(path)).collect()
}

#[cfg(test)]
mod tests;
