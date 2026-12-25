//! A small log for reports about problems. It takes only fixed texts from the source code, numbers
//! and error codes, so it cannot hold a window title, a path, recognised text, a link or a secret.
use crate::naming::Stamp;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

/// Then the file becomes `<program>.old.log` and a new one starts, so there are never more than two.
const LIMIT: u64 = 128 * 1024;

pub struct Log {
    folder: PathBuf,
    program: &'static str,
    limit: u64,
    turn: Mutex<()>,
}

impl Log {
    /// Writes nothing yet. Each program has its own file, because one cannot rename a file that the
    /// other is writing.
    pub fn new(folder: impl Into<PathBuf>, program: &'static str) -> Self {
        Self {
            folder: folder.into(),
            program,
            limit: LIMIT,
            turn: Mutex::new(()),
        }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join(format!("{}.log", self.program))
    }

    /// `error` can be any text. Only the error codes in it are kept.
    pub fn failed(&self, what: &'static str, error: &str) {
        let codes = codes(error);
        let line = match codes.is_empty() {
            true => format!("{what} failed"),
            false => format!("{what} failed: {}", codes.join(", ")),
        };
        self.line(&line);
    }

    pub fn note(&self, what: &'static str, numbers: &[i64]) {
        let mut line = what.to_owned();
        for number in numbers {
            line.push_str(&format!(" {number}"));
        }
        self.line(&line);
    }

    /// Trouble with the log must never disturb the work, so it is ignored.
    fn line(&self, text: &str) {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self.append(text);
    }

    fn append(&self, text: &str) -> io::Result<()> {
        let file = self.file();
        fs::create_dir_all(&self.folder)?;
        if fs::metadata(&file).is_ok_and(|m| m.len() >= self.limit) {
            fs::rename(&file, self.folder.join(format!("{}.old.log", self.program)))?;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let t = Stamp::from_unix_ms(now.map_or(0, |d| d.as_millis() as i64), 0);
        let time = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}Z",
            t.year, t.month, t.day, t.hour, t.minute, t.second, t.millisecond
        );
        // One write, so a second thread or a forced stop cannot mix two lines. No open file stays.
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?
            .write_all(format!("{time} {text}\n").as_bytes())
    }
}

/// `os error 5` and `0x80070005`, as Rust and the Windows library write them.
fn codes(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (start, is_code) in [
        ("os error ", (|b| b.is_ascii_digit()) as fn(&u8) -> bool),
        ("0x", |b| b.is_ascii_hexdigit()),
    ] {
        for (at, _) in text.match_indices(start) {
            let rest = &text[at + start.len()..];
            let length = rest.bytes().take_while(is_code).count();
            let whole = match start {
                // Exactly the size of a Windows code, so a longer number, perhaps a key, stays out.
                "0x" => length == 8,
                _ => (1..=5).contains(&length),
            };
            let code = format!("{start}{}", &rest[..length]);
            if whole && !found.contains(&code) {
                found.push(code);
            }
        }
    }
    found
}

static SHARED: OnceLock<Log> = OnceLock::new();

/// Starts the log of this program and also records panics from now on. Later calls do nothing.
pub fn start(folder: impl Into<PathBuf>, program: &'static str) {
    if SHARED.set(Log::new(folder, program)).is_err() {
        return;
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if let Some(log) = SHARED.get() {
            // The message itself can quote what the program was working on.
            let place = panic.location().map(|l| (l.file(), l.line()));
            let (file, line) = place.unwrap_or(("unknown", 0));
            log.line(&format!("PANIC at {}:{line}", short(Path::new(file))));
        }
        usual(panic);
    }));
}

/// Without the first folders, which can name the person who built the program.
fn short(file: &Path) -> String {
    let parts: Vec<_> = file.iter().map(|p| p.to_string_lossy()).collect();
    parts[parts.len().saturating_sub(3)..].join("/")
}

/// Does nothing before `start`, so tests and demos leave no file.
pub fn note(what: &'static str, numbers: &[i64]) {
    if let Some(log) = SHARED.get() {
        log.note(what, numbers);
    }
}

/// As `Log::failed`.
pub fn failed(what: &'static str, error: impl std::fmt::Display) {
    if let Some(log) = SHARED.get() {
        log.failed(what, &error.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codes_of_an_error_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let log = Log::new(folder.path().join("logs"), "test");
        let secret = r"C:\Users\ann\Payroll 2031.png token=0x0123456789abcdef";
        log.failed(
            "Saving a capture",
            &format!("{secret}: Access is denied. (os error 5); (0x80070005)"),
        );
        log.failed("Reading the settings", secret);
        log.note("Screens", &[2, -1920]);
        let text = fs::read_to_string(log.file()).unwrap();
        let lines: Vec<_> = text.lines().map(|l| &l[25..]).collect();
        assert_eq!(
            lines,
            [
                "Saving a capture failed: os error 5, 0x80070005",
                "Reading the settings failed",
                "Screens 2 -1920"
            ]
        );
    }

    #[test]
    fn the_log_stays_small_and_a_missing_folder_is_no_problem() {
        let folder = tempfile::tempdir().unwrap();
        let mut log = Log::new(folder.path().join("logs"), "test");
        log.limit = 2_000;
        for i in 0..500 {
            log.note("Line", &[i]);
        }
        let sizes: Vec<_> = fs::read_dir(folder.path().join("logs"))
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.iter().all(|s| *s < 2_100), "{sizes:?}");
        assert!(fs::read_to_string(log.file()).unwrap().contains("Line 499"));

        fs::write(folder.path().join("file"), "x").unwrap();
        Log::new(folder.path().join("file"), "test").note("Nothing", &[]);
    }

    #[test]
    fn the_place_of_a_panic_names_no_person() {
        let file: PathBuf = ["home", "ann", "registry", "winit-0.30", "src", "window.rs"]
            .iter()
            .collect();
        assert_eq!(short(&file), "winit-0.30/src/window.rs");
    }
}
