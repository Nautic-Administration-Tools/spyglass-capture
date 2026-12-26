//! What the installer asks of the program: `spyglass --installer quit | start-on | start-off |
//! remove`. No window opens. The exit code is the answer.
use crate::session::sign_in::{bring_in_step, command_line};
use anyhow::{bail, ensure, Context, Result};
use spyglass_core::{paths::Paths, settings::Settings};
use spyglass_platform::SignInStart;
use spyglass_ui_model::{
    commands::CommandId,
    link,
    studio::{ask_resident, Question, RESIDENT, STUDIO},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub const INSTALLER: &str = "--installer";
/// A long recording must be finished and saved first.
const TIME_TO_END: Duration = Duration::from_secs(30);

pub fn run(action: Option<&str>) -> Result<()> {
    let paths = Paths::find()?;
    let program = std::env::current_exe()?;
    // A copy with a data folder of its own leaves the start at sign-in alone.
    let system = match std::env::var_os("SPYGLASS_DATA_DIR") {
        None => spyglass_platform::sign_in_start(),
        Some(_) => None,
    };
    match action {
        Some("quit") => quit(paths.data(), TIME_TO_END),
        Some("start-on") => start(&paths, system.as_deref(), &program, true),
        Some("start-off") => start(&paths, system.as_deref(), &program, false),
        Some("remove") => {
            // A portable copy elsewhere keeps its own menu, and so does a copy for tests.
            if system.is_some() && spyglass_platform::explorer_menu::is_of(&program) {
                spyglass_platform::explorer_menu::set(false, &program)
                    .map_err(anyhow::Error::msg)?;
            }
            remove(system.as_deref(), &program)
        }
        _ => bail!("Unknown request of the installer"),
    }
}

/// Ends the program in the tray in the normal way, so recordings and captures are saved. Fails
/// when it, or a window of Spyglass, is still open afterwards.
fn quit(data: &Path, patience: Duration) -> Result<()> {
    if link::is_running(data, RESIDENT) {
        // It may be ending already, and then it does not answer.
        let _ = ask_resident(data, &Question::Run(CommandId::Quit));
        let end = Instant::now() + patience;
        while link::is_running(data, RESIDENT) {
            ensure!(Instant::now() < end, "Spyglass Capture is still running");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    ensure!(
        !link::is_running(data, STUDIO),
        "A window of Spyglass Capture is still open"
    );
    Ok(())
}

/// The answer to "Start with Windows" goes into the settings, because the program follows those.
fn start(paths: &Paths, system: Option<&dyn SignInStart>, program: &Path, on: bool) -> Result<()> {
    let file = paths.settings_file();
    if Settings::load(&file)?.start_with_system != on {
        std::fs::create_dir_all(paths.data()).context("The data folder cannot be used")?;
        Settings::change_soon(&file, |s| s.start_with_system = on)?;
    }
    if let Some(system) = system {
        bring_in_step(system, &command_line(program), on, on)?;
    }
    Ok(())
}

/// Before an uninstall. A portable copy elsewhere keeps its own start at sign-in.
fn remove(system: Option<&dyn SignInStart>, program: &Path) -> Result<()> {
    let Some(system) = system else {
        return Ok(());
    };
    let ours = command_line(program);
    if system
        .entry()?
        .is_some_and(|e| e.eq_ignore_ascii_case(&ours))
    {
        system.remove_entry()?;
        system.enable()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::sign_in::tests::Fake;
    use spyglass_core::paths::Places;
    use std::sync::mpsc;

    const PROGRAM: &str = "C:\\new\\spyglass.exe";
    const OURS: &str = "\"C:\\new\\spyglass.exe\" --background";

    #[test]
    fn the_answer_reaches_the_settings_and_the_system_and_nothing_else_changes() {
        let folder = tempfile::tempdir().unwrap();
        let places = Places {
            forced_data: Some(folder.path().join("new")),
            ..Places::default()
        };
        let paths = Paths::choose(&places).unwrap();
        let system = Fake::default();
        let program = Path::new(PROGRAM);

        start(&paths, Some(&system), program, false).unwrap();
        assert!(!paths.data().exists(), "nothing to write down");

        // The user asks for it again after switching it off in Task Manager.
        *system.disabled.lock().unwrap() = true;
        start(&paths, Some(&system), program, true).unwrap();
        assert_eq!(system.entry().unwrap().as_deref(), Some(OURS));
        assert!(!system.disabled_by_user().unwrap());
        assert!(
            Settings::load(&paths.settings_file())
                .unwrap()
                .start_with_system
        );

        start(&paths, Some(&system), program, false).unwrap();
        assert_eq!(system.entry().unwrap(), None);
        assert!(
            !Settings::load(&paths.settings_file())
                .unwrap()
                .start_with_system
        );
    }

    #[test]
    fn unreadable_settings_are_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let places = Places {
            forced_data: Some(folder.path().into()),
            ..Places::default()
        };
        let paths = Paths::choose(&places).unwrap();
        std::fs::write(paths.settings_file(), "not settings").unwrap();
        let system = Fake::default();
        start(&paths, Some(&system), Path::new(PROGRAM), true).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(paths.settings_file()).unwrap(),
            "not settings"
        );
        assert_eq!(system.entry().unwrap(), None);
    }

    #[test]
    fn an_uninstall_removes_only_the_start_of_this_copy() {
        let system = Fake::default();
        let other = "\"D:\\portable\\spyglass.exe\" --background";
        *system.entry.lock().unwrap() = Some(other.into());
        remove(Some(&system), Path::new(PROGRAM)).unwrap();
        assert_eq!(system.entry().unwrap().as_deref(), Some(other));
        *system.entry.lock().unwrap() = Some(OURS.into());
        remove(Some(&system), Path::new(PROGRAM)).unwrap();
        assert_eq!(system.entry().unwrap(), None);
    }

    #[test]
    fn quit_waits_until_the_running_copy_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        quit(&data.join("never used"), Duration::ZERO).unwrap();
        assert!(!data.join("never used").exists());

        let (asked, was_asked) = mpsc::channel();
        let first = link::claim(data, RESIDENT, "", move |q| {
            asked.send(q.to_owned()).unwrap();
            None
        })
        .unwrap();
        quit(data, Duration::ZERO).unwrap_err();
        let question = was_asked.recv().unwrap();
        let expected = serde_json::to_string(&Question::Run(CommandId::Quit)).unwrap();
        assert_eq!(question, expected);
        let ending = std::thread::spawn(move || {
            was_asked.recv().unwrap();
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        quit(data, Duration::from_secs(20)).unwrap();
        ending.join().unwrap();

        let _studio = link::claim(data, STUDIO, "", |_| None).unwrap();
        let error = quit(data, Duration::ZERO).unwrap_err().to_string();
        assert!(error.contains("window"), "{error}");
    }
}
