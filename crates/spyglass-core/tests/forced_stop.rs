//! Kills a real program while it saves, and looks at what is left. The program is this test itself,
//! started again with a role.
use spyglass_core::{
    files,
    library::{Autosaver, Library},
    settings::Settings,
};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ROLE: &str = "SPYGLASS_TEST_ROLE";
const FOLDER: &str = "SPYGLASS_TEST_FOLDER";
const READY: &str = "the child is working";

fn now_ms() -> u64 {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    passed.as_millis() as u64
}

/// As large as a real capture.
fn picture() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(3_000_000, 7);
    bytes.extend(b"IEND\xae\x42\x60\x82");
    bytes
}

fn library(folder: &Path) -> Library {
    Library::new(folder.join("edits"), folder.join("rescue"))
}

/// Not a test of its own: does nothing without a role.
#[test]
fn child() {
    let Ok(role) = std::env::var(ROLE) else {
        return;
    };
    let folder = std::path::PathBuf::from(std::env::var_os(FOLDER).unwrap());
    println!("\n{READY}");
    // If the parent disappears, this must not run for ever.
    let end = Instant::now() + Duration::from_secs(60);
    match role.as_str() {
        "captures" => {
            let (library, bytes) = (library(&folder), picture());
            while Instant::now() < end {
                let shots = folder.join("shots");
                library
                    .save_original(&shots, "shot", "png", &bytes)
                    .unwrap();
            }
        }
        "settings" => {
            let mut settings = Settings::default();
            while Instant::now() < end {
                settings.advanced.panel_seconds = settings.advanced.panel_seconds % 60 + 1;
                settings.save(&folder.join("settings.json")).unwrap();
            }
        }
        "edits" => {
            let library = library(&folder);
            let mut edit = library.open(&folder.join("shot.png")).unwrap();
            let saver = Autosaver::start(library);
            while Instant::now() < end {
                edit.document.next_id = now_ms();
                saver.changed(edit.clone());
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        other => panic!("{other}"),
    }
}

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        // On Windows this is TerminateProcess: no destructor and no handler runs.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(role: &str, folder: &Path) -> Running {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(FOLDER, folder)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    let running = Running(child);
    assert!(out.lines().any(|line| line.unwrap() == READY));
    running
}

/// Different moments, without a random number that nobody can repeat.
fn moments() -> impl Iterator<Item = Duration> {
    (0..24u64).map(|i| Duration::from_millis(20 + i * 37 % 90))
}

#[test]
fn every_capture_is_whole_or_can_be_named_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let shots = dir.path().join("shots");
    let (whole, mut unnamed) = (picture(), 0);
    for moment in moments() {
        let child = start("captures", dir.path());
        std::thread::sleep(moment);
        drop(child);
        unnamed += files::rescue_leftovers(&shots, 0, Duration::ZERO).len();
        files::remove_leftovers(&shots, 0, Duration::ZERO);
        for entry in std::fs::read_dir(&shots).into_iter().flatten() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            assert!(bytes == whole, "{path:?} has {} bytes", bytes.len());
        }
    }
    let kept = std::fs::read_dir(&shots).unwrap().count();
    println!("{kept} captures, {unnamed} of them named after the stop");
    assert!(kept > 0);
}

#[test]
fn settings_are_always_readable() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    for moment in moments() {
        let child = start("settings", dir.path());
        std::thread::sleep(moment);
        drop(child);
        Settings::load(&file).unwrap();
    }
    assert!(file.exists());
}

#[test]
fn a_stop_costs_at_most_five_seconds_of_edits() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("shot.png"), picture()).unwrap();
    for moment in [3_000, 4_900, 6_100] {
        let child = start("edits", dir.path());
        std::thread::sleep(Duration::from_millis(moment));
        let stopped = now_ms();
        drop(child);
        let found = library(dir.path()).unfinished().unwrap();
        assert!(found.unreadable.is_empty());
        let lost = stopped.saturating_sub(found.edits[0].document.next_id);
        println!("{lost} ms of edits lost");
        assert!(lost < 5_000, "{lost} ms");
    }
}
