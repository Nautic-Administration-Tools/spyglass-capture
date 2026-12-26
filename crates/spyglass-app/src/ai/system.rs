//! What the studio asks of other programs and of Windows for this subject, so that tests can stand
//! in for them.
use anyhow::{Context as _, Result};
use std::{io, path::Path, process::Command};

pub trait AiSystem: Send + Sync {
    /// Lets the queue be worked on.
    fn start_work(&self) -> io::Result<()>;
    /// Looks at the files of a folder with rules. `Scan::Skip` ends when all are remembered, and
    /// fails when they are not. Call it off the UI thread.
    fn start_scan(&self, folder: &Path, scan: Scan) -> io::Result<()>;
    /// Runs `spyglass-ai` with these words and gives what it printed.
    fn ask(&self, words: &[&str]) -> Result<String>;
    fn explorer_menu_is_on(&self) -> bool;
    fn set_explorer_menu(&self, on: bool) -> Result<()>;
}

/// What a look at a folder does with the files that are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    /// Converts what is new.
    New,
    /// Only remembers them, so that just what comes later is converted.
    Skip,
    /// Converts all of them once more.
    Again,
}

/// Does nothing, for a studio that was made without the real system.
pub struct NoAi;

impl AiSystem for NoAi {
    fn start_work(&self) -> io::Result<()> {
        Ok(())
    }
    fn start_scan(&self, _: &Path, _: Scan) -> io::Result<()> {
        Ok(())
    }
    fn ask(&self, _: &[&str]) -> Result<String> {
        anyhow::bail!("not available")
    }
    fn explorer_menu_is_on(&self) -> bool {
        false
    }
    fn set_explorer_menu(&self, _: bool) -> Result<()> {
        anyhow::bail!("not available")
    }
}

pub struct SystemAi;

/// A program that opens no window of its own.
fn hidden(program: std::path::PathBuf) -> Command {
    let mut command = Command::new(program);
    command.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_CONSOLE: u32 = 0x0800_0000;
        command.creation_flags(NO_CONSOLE);
    }
    command
}

impl AiSystem for SystemAi {
    fn start_work(&self) -> io::Result<()> {
        spyglass_platform::work::start_ai_work()
    }
    fn start_scan(&self, folder: &Path, scan: Scan) -> io::Result<()> {
        let option = match scan {
            Scan::New => return spyglass_platform::work::start_ai_scan(folder),
            Scan::Skip => "--skip",
            Scan::Again => "--again",
        };
        let program = spyglass_platform::work::ai_program().ok_or(io::ErrorKind::NotFound)?;
        let mut command = hidden(program);
        command
            .arg(spyglass_core::ai::SCAN)
            .arg(option)
            .arg(folder)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if scan != Scan::Skip {
            return command.spawn().map(drop);
        }
        match command.status()? {
            done if done.success() => Ok(()),
            done => Err(io::Error::other(format!("spyglass-ai scan: {done}"))),
        }
    }
    fn ask(&self, words: &[&str]) -> Result<String> {
        let program = spyglass_platform::work::ai_program()
            .context("The part of Spyglass that does this is missing. Install Spyglass again.")?;
        let mut command = hidden(program);
        command.args(words);
        let done = command.output()?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
        if !done.status.success() {
            anyhow::bail!("{}", text(&done.stderr));
        }
        Ok(text(&done.stdout))
    }
    fn explorer_menu_is_on(&self) -> bool {
        spyglass_platform::explorer_menu::is_on()
    }
    fn set_explorer_menu(&self, on: bool) -> Result<()> {
        let program = std::env::current_exe()?;
        spyglass_platform::explorer_menu::set(on, &program).map_err(anyhow::Error::msg)
    }
}

/// Stands in for `spyglass-ai` in tests.
#[cfg(test)]
pub mod fake {
    use super::{AiSystem, Scan};
    use anyhow::Result;
    use std::{
        path::{Path, PathBuf},
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Mutex,
        },
    };

    type Hook = Box<dyn Fn(Scan) -> std::io::Result<()> + Send>;

    /// Notes what the studio asked of `spyglass-ai` and of Windows.
    #[derive(Default)]
    pub struct FakeAi {
        pub started: AtomicUsize,
        pub cannot_start: AtomicBool,
        pub scanned: Mutex<Vec<(PathBuf, Scan)>>,
        /// Runs during a scan, and can make it fail.
        pub on_scan: Mutex<Option<Hook>>,
        pub asked: Mutex<Vec<Vec<String>>>,
        /// What `spyglass-ai` prints, by its first words.
        pub answers: Mutex<Vec<(String, String)>>,
        pub explorer: AtomicBool,
    }

    impl AiSystem for FakeAi {
        fn start_work(&self) -> std::io::Result<()> {
            self.started.fetch_add(1, Ordering::Relaxed);
            match self.cannot_start.load(Ordering::Relaxed) {
                true => Err(std::io::ErrorKind::NotFound.into()),
                false => Ok(()),
            }
        }
        fn start_scan(&self, folder: &Path, scan: Scan) -> std::io::Result<()> {
            self.scanned.lock().unwrap().push((folder.into(), scan));
            let hook = self.on_scan.lock().unwrap();
            hook.as_ref().map_or(Ok(()), |hook| hook(scan))
        }
        fn ask(&self, words: &[&str]) -> Result<String> {
            let line = words.join(" ");
            self.asked
                .lock()
                .unwrap()
                .push(words.iter().map(|w| (*w).to_owned()).collect());
            let answers = self.answers.lock().unwrap();
            let found = answers.iter().find(|(start, _)| line.starts_with(start));
            match found {
                Some((_, answer)) => Ok(answer.clone()),
                None => anyhow::bail!("nothing answers {line}"),
            }
        }
        fn explorer_menu_is_on(&self) -> bool {
            self.explorer.load(Ordering::Relaxed)
        }
        fn set_explorer_menu(&self, on: bool) -> Result<()> {
            self.explorer.store(on, Ordering::Relaxed);
            Ok(())
        }
    }
}
