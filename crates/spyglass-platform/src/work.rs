//! Programs in the background, and what they may take of the computer.
use std::{io, path::Path, process::Command};

#[cfg(all(windows, feature = "work"))]
pub use crate::windows::work::{free_disk, memory, memory_of, power, take_share, Together};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Mains,
    Battery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    /// Only what nothing else needs, on the efficient cores.
    Quiet,
    Balanced,
    Full,
}

impl From<spyglass_core::ai::Speed> for Share {
    fn from(speed: spyglass_core::ai::Speed) -> Self {
        use spyglass_core::ai::Speed;
        match speed {
            Speed::Quiet => Self::Quiet,
            Speed::Balanced => Self::Balanced,
            Speed::Full => Self::Full,
        }
    }
}

/// `spyglass-ai` beside this program, when it was installed.
pub fn ai_program() -> Option<std::path::PathBuf> {
    let name = format!(
        "{}{}",
        spyglass_core::ai::PROGRAM,
        std::env::consts::EXE_SUFFIX
    );
    let program = std::env::current_exe().ok()?.with_file_name(name);
    program.is_file().then_some(program)
}

/// Lets the queue be worked on. Call it after a job was added, a part agreed to or the pause ended.
/// When a worker runs already, this one ends at once. It stays when the caller ends.
pub fn start_ai_work() -> io::Result<()> {
    start_ai(&[spyglass_core::ai::WORK.as_ref()])
}

/// Looks for new files in a folder with rules.
pub fn start_ai_scan(folder: &Path) -> io::Result<()> {
    start_ai(&[spyglass_core::ai::SCAN.as_ref(), folder.as_os_str()])
}

/// Clears the history of captures whose files were deleted, at low priority.
pub fn start_ai_tidy() -> io::Result<()> {
    start_ai(&[spyglass_core::ai::TIDY.as_ref()])
}

fn start_ai(arguments: &[&std::ffi::OsStr]) -> io::Result<()> {
    let program = ai_program().ok_or(io::ErrorKind::NotFound)?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_CONSOLE: u32 = 0x0800_0000;
        command.creation_flags(NO_CONSOLE);
        crate::windows::keep_own_lines();
    }
    command.spawn().map(drop)
}
