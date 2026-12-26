//! Keeps captures and edits safe. The original is written first, and only "Overwrite" puts another
//! picture in its place. Edits are
//! JSON files in the data folder, linked to their originals, so the Pictures folder stays clean.
mod autosave;
pub use autosave::Autosaver;

use crate::{document::Document, files, registry::Problem};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

type Late = mpsc::Receiver<io::Result<PathBuf>>;

const VERSION: u32 = 1;
/// A network drive that is away can hold a program for a minute. The capture must be safe before
/// that, also when the user quits.
const PATIENCE: Duration = Duration::from_secs(8);
/// For the rescue folder, when the disk may have refused the name itself.
const PLAIN_NAME: &str = "Capture";

#[derive(Clone, Debug)]
pub struct Library {
    edits: PathBuf,
    rescue: PathBuf,
    patience: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    /// Set when the capture folder failed and the capture is in the rescue folder instead.
    /// Show it to the user.
    pub problem: Option<Problem>,
}

/// Recognises an original after it was moved or renamed, and notices when it was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    size: u64,
    hash: u64,
}

/// The file format.
#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    original: PathBuf,
    fingerprint: Fingerprint,
    unfinished: bool,
    document: Document,
}

/// An editable capture. Change `document`, then hand a copy to `Autosaver` or `Library::autosave`.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    file: PathBuf,
    original: PathBuf,
    fingerprint: Fingerprint,
    unfinished: bool,
    pub document: Document,
}

impl Edit {
    pub fn original(&self) -> &Path {
        &self.original
    }
    /// The JSON file. It exists after the first save.
    pub fn file(&self) -> &Path {
        &self.file
    }
    pub fn is_unfinished(&self) -> bool {
        self.unfinished
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalState {
    Present,
    Missing,
    /// Another image has this name now, so the annotations may not fit.
    Changed,
}

#[derive(Clone, Debug, Default)]
pub struct Recovery {
    pub edits: Vec<Edit>,
    /// Left as they are. Name them to the user.
    pub unreadable: Vec<PathBuf>,
}

impl Library {
    /// `edits` and `rescue` are `Paths::edits` and `Paths::rescued_captures`.
    pub fn new(edits: impl Into<PathBuf>, rescue: impl Into<PathBuf>) -> Self {
        Self {
            edits: edits.into(),
            rescue: rescue.into(),
            patience: PATIENCE,
        }
    }

    /// How long the capture folder may take before the rescue folder is used.
    pub fn with_patience(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    /// Writes an encoded capture and waits until it is on the disk. Never replaces a file. Uses
    /// the rescue folder when `folder` fails, for example because a network drive is away.
    pub fn save_original(
        &self,
        folder: &Path,
        stem: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<Saved, Problem> {
        let (result, late) = self.write_in_time(folder, stem, extension, bytes);
        let first = match result {
            Ok(path) => {
                return Ok(Saved {
                    path,
                    problem: None,
                })
            }
            Err(error) => error,
        };
        let rescued = files::write_new(&self.rescue, stem, extension, bytes)
            .or_else(|_| files::write_new(&self.rescue, PLAIN_NAME, extension, bytes));
        let why = files::reason(&first).map_or(String::new(), |why| format!("{why}. "));
        match rescued {
            Ok(path) => {
                // From here on a drive that wakes up must not add a second copy.
                drop(late);
                let message = format!(
                    "{why}The capture could not be saved in {}. It is safe in {}.",
                    folder.display(),
                    path.display()
                );
                Ok(Saved {
                    path,
                    problem: Some(Problem::new(message, first.to_string())),
                })
            }
            Err(second) => {
                // The capture folder may still have made it in the meantime.
                if let Some(Ok(Ok(path))) = late.map(|late| late.try_recv()) {
                    return Ok(Saved {
                        path,
                        problem: None,
                    });
                }
                Err(Problem::new(
                    format!(
                        "{why}The capture could not be saved in {} or {}. Copy it or save it elsewhere before closing it.",
                        folder.display(),
                        self.rescue.display()
                    ),
                    format!("{first}; {second}"),
                ))
            }
        }
    }

    /// Writes on a thread of its own, which nobody waits for longer than `patience`. The second
    /// value brings the result when that thread is late. Without it, a late file is removed again.
    fn write_in_time(
        &self,
        folder: &Path,
        stem: &str,
        extension: &str,
        bytes: &[u8],
    ) -> (io::Result<PathBuf>, Option<Late>) {
        let (send, late) = mpsc::sync_channel(0);
        let work = {
            let (folder, bytes) = (folder.to_owned(), bytes.to_owned());
            let (stem, extension) = (stem.to_owned(), extension.to_owned());
            move || {
                let result = files::write_new(&folder, &stem, &extension, &bytes);
                if let Err(mpsc::SendError(Ok(path))) = send.send(result) {
                    let _ = fs::remove_file(path);
                }
            }
        };
        if std::thread::Builder::new().spawn(work).is_err() {
            return (files::write_new(folder, stem, extension, bytes), None);
        }
        match late.recv_timeout(self.patience) {
            Ok(result) => (result, None),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                (Err(io::ErrorKind::TimedOut.into()), Some(late))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                (Err(io::Error::other("the writing thread ended")), None)
            }
        }
    }

    /// Saves an exported image beside its original as `name edited.png`. Never replaces a file.
    pub fn save_edited(
        &self,
        original: &Path,
        extension: &str,
        bytes: &[u8],
    ) -> Result<Saved, Problem> {
        let stem = original.file_stem().unwrap_or_default().to_string_lossy();
        let folder = original.parent().unwrap_or(Path::new("."));
        self.save_original(folder, &format!("{stem} edited"), extension, bytes)
    }

    /// Opens the earlier edits of a capture, or starts new ones. Writes nothing. Edits are also
    /// found after the original was moved or renamed.
    pub fn open(&self, original: &Path) -> Result<Edit, Problem> {
        let original = std::path::absolute(original).map_err(|e| cannot_open(original, &e))?;
        let bytes = files::read(&original).map_err(|e| cannot_open(&original, &e))?;
        let fingerprint = Fingerprint::of(&bytes);
        let prefix = format!("{:016x}-{:x}-", fingerprint.hash, fingerprint.size);
        let mut moved = None;
        for file in self.files()? {
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            if !name.starts_with(&prefix) {
                continue;
            }
            // Not skipped when unreadable: starting afresh would hide the user's edits.
            let edit = read(&file)?;
            if same_file(&edit.original, &original) {
                return Ok(edit);
            }
            if !edit.original.exists() {
                moved = Some(Edit {
                    original: original.clone(),
                    ..edit
                });
            }
        }
        if let Some(edit) = moved {
            return Ok(edit);
        }
        // The path is part of the name, so equal images opened side by side do not share a file.
        // The number helps when an earlier original with this name was moved away.
        let place = Fingerprint::of(original.to_string_lossy().as_bytes()).hash;
        let mut file = self.edits.join(format!("{prefix}{place:016x}.json"));
        let mut number = 2;
        while file.exists() {
            file = self
                .edits
                .join(format!("{prefix}{place:016x}-{number}.json"));
            number += 1;
        }
        Ok(Edit {
            file,
            original,
            fingerprint,
            unfinished: false,
            document: Document::default(),
        })
    }

    /// Saves the edits and marks them as unfinished, so `unfinished` finds them after a crash.
    pub fn autosave(&self, edit: &Edit) -> Result<(), Problem> {
        write(edit, true)
    }

    /// Saves the edits and marks them as done, when the user closes the editor.
    pub fn finish(&self, edit: &Edit) -> Result<(), Problem> {
        write(edit, false)
    }

    /// The original has another name now, and something else may have the old one. The edits are done
    /// and stay with the original.
    pub fn moved(&self, edit: &Edit, original: &Path) -> Result<(), Problem> {
        let original = original.to_path_buf();
        let edit = edit.clone();
        write(&Edit { original, ..edit }, false)
    }

    /// Removes the edits. The original stays.
    pub fn discard(&self, edit: &Edit) -> Result<(), Problem> {
        match fs::remove_file(&edit.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Problem::new(
                format!("The edits in {} could not be removed.", edit.file.display()),
                e.to_string(),
            )),
            _ => Ok(()),
        }
    }

    /// Edits that were still open when the program stopped. Call it at start, before any editor
    /// opens. One bad file does not hide the others.
    pub fn unfinished(&self) -> Result<Recovery, Problem> {
        let mut found = Recovery::default();
        for file in self.files()? {
            match read(&file) {
                Ok(edit) if edit.unfinished => found.edits.push(edit),
                Ok(_) => {}
                Err(_) => found.unreadable.push(file),
            }
        }
        Ok(found)
    }

    pub fn original_state(&self, edit: &Edit) -> OriginalState {
        match fs::read(&edit.original) {
            Ok(bytes) if Fingerprint::of(&bytes) == edit.fingerprint => OriginalState::Present,
            Ok(_) => OriginalState::Changed,
            Err(_) => OriginalState::Missing,
        }
    }

    fn files(&self) -> Result<Vec<PathBuf>, Problem> {
        let problem = |e: io::Error| {
            Problem::new(
                format!(
                    "The folder with edits {} cannot be read.",
                    self.edits.display()
                ),
                e.to_string(),
            )
        };
        let entries = match fs::read_dir(&self.edits) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(problem(e)),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry.map_err(problem)?.path();
            if path.extension().is_some_and(|e| e == "json") {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }
}

impl Fingerprint {
    /// FNV-1a. It tells files apart; it is no protection against forgery.
    fn of(bytes: &[u8]) -> Self {
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self {
            size: bytes.len() as u64,
            hash,
        }
    }
}

/// Also true when only the spelling differs, such as upper and lower case on Windows.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

fn cannot_open(path: &Path, error: &io::Error) -> Problem {
    Problem::new(
        format!("The capture {} cannot be opened.", path.display()),
        error.to_string(),
    )
}

fn read(file: &Path) -> Result<Edit, Problem> {
    let problem = |detail: String| {
        Problem::new(
            format!(
                "The edits in {} cannot be read. The file was left unchanged.",
                file.display()
            ),
            detail,
        )
    };
    let bytes = files::read(file).map_err(|e| problem(e.to_string()))?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| problem(e.to_string()))?;
    let version = value.get("version").and_then(|v| v.as_u64());
    if version != Some(u64::from(VERSION)) {
        return Err(problem(format!("edit file version {version:?}")));
    }
    let record: Record = serde_json::from_value(value).map_err(|e| problem(e.to_string()))?;
    Ok(Edit {
        file: file.to_path_buf(),
        original: record.original,
        fingerprint: record.fingerprint,
        unfinished: record.unfinished,
        document: record.document,
    })
}

fn write(edit: &Edit, unfinished: bool) -> Result<(), Problem> {
    let record = Record {
        version: VERSION,
        original: edit.original.clone(),
        fingerprint: edit.fingerprint,
        unfinished,
        document: edit.document.clone(),
    };
    serde_json::to_vec(&record)
        .map_err(io::Error::from)
        .and_then(|json| files::write_atomic(&edit.file, &json))
        .map_err(|e| {
            Problem::new(
                format!(
                    "{}The edits of {} could not be saved. The original capture is safe. Keep the editor open and try again.",
                    files::reason(&e).map_or(String::new(), |why| format!("{why}. ")),
                    edit.original.display()
                ),
                e.to_string(),
            )
        })
}

#[cfg(test)]
mod tests;
