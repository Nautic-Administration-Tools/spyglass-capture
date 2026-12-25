//! "Start with Windows": the settings file says what the user wants, and this brings the system in
//! step with it.
use super::{Session, Task};
use spyglass_core::{log, settings::Settings};
use spyglass_platform::SignInStart;
use spyglass_ui_model::studio::BACKGROUND;
use std::{path::Path, sync::Arc};

const TURNED_OFF: &str = "Windows does not start Spyglass because it was switched off in Task \
                          Manager. Switch \"Start with Windows\" off and on again to change that.";
const FAILED: &str = "Spyglass could not change the start-up setting of Windows.";

#[derive(Default)]
pub(super) struct SignIn {
    /// `None` in tests and automated runs, which leave the system alone.
    system: Option<Arc<dyn SignInStart>>,
    command: String,
    /// What the last readable settings file said.
    wanted_before: Option<bool>,
    /// The system will start this program at the next sign-in.
    starts: bool,
    pub(super) problem: Option<String>,
}

/// What the system runs at sign-in.
pub(crate) fn command_line(program: &Path) -> String {
    format!("\"{}\" {BACKGROUND}", program.display())
}

/// Makes the system do what the user wants. The answer is a reason why it will not start anyway.
pub(crate) fn bring_in_step(
    system: &dyn SignInStart,
    command: &str,
    on: bool,
    asked: bool,
) -> anyhow::Result<Option<&'static str>> {
    if !on {
        if system.entry()?.is_some() {
            system.remove_entry()?;
        }
        return Ok(None);
    }
    // Also after a new version went to another folder.
    if system.entry()?.as_deref() != Some(command) {
        system.set_entry(command)?;
    }
    if !system.disabled_by_user()? {
        return Ok(None);
    }
    if asked {
        system.enable()?;
        return Ok(None);
    }
    Ok(Some(TURNED_OFF))
}

impl Session {
    /// `program` is this program. The setting is applied at once.
    pub fn use_sign_in(&mut self, system: Arc<dyn SignInStart>, program: &Path) {
        self.sign_in.system = Some(system);
        self.sign_in.command = command_line(program);
        self.apply_sign_in(false);
    }

    /// Whether Spyglass really starts at sign-in. `None` where that cannot be chosen.
    pub fn starts_with_system(&self) -> Option<bool> {
        self.sign_in.system.as_ref().map(|_| self.sign_in.starts)
    }

    /// The user may have changed it in Task Manager. Returns quickly and changes nothing.
    pub fn look_at_sign_in(&mut self) {
        let Some(system) = &self.sign_in.system else {
            return;
        };
        let ours =
            matches!(system.entry(), Ok(Some(c)) if c.eq_ignore_ascii_case(&self.sign_in.command));
        self.sign_in.starts = ours && !system.disabled_by_user().unwrap_or(false);
    }

    /// `asked`: the user just switched it on, so an earlier "off" in Task Manager is taken back.
    pub(super) fn apply_sign_in(&mut self, asked: bool) {
        // Without readable settings nobody knows what the user wants.
        if self.settings_problem.is_some() {
            return;
        }
        let on = self.settings.start_with_system;
        let asked = asked || (on && self.sign_in.wanted_before == Some(false));
        self.sign_in.wanted_before = Some(on);
        let Some(system) = self.sign_in.system.clone() else {
            return;
        };
        let done = bring_in_step(&*system, &self.sign_in.command, on, asked);
        self.sign_in.problem = match done {
            Ok(problem) => problem.map(str::to_owned),
            Err(e) => {
                log::failed("Changing the start at sign-in", format!("{e:#}"));
                Some(FAILED.into())
            }
        };
        self.look_at_sign_in();
    }

    /// The line in the tray menu.
    pub fn toggle_start_with_system(&mut self) -> Vec<Task> {
        self.look_at_sign_in();
        let wanted = !self.sign_in.starts;
        let file = self.paths.settings_file();
        // Read again, so that nothing that was changed meanwhile gets lost.
        let saved = Settings::load(&file).and_then(|mut settings| {
            settings.start_with_system = wanted;
            settings.save(&file)
        });
        match saved {
            Ok(()) => {
                self.reload_settings();
                self.apply_sign_in(wanted);
                if let Some(why) = self.sign_in.problem.clone() {
                    self.flow.notice("Start with Windows did not change", why);
                }
            }
            Err(e) => {
                log::failed("Saving the settings", format!("{e:?}"));
                self.flow
                    .notice("Start with Windows did not change", e.to_string());
            }
        }
        self.changes += 1;
        Vec::new()
    }
}

#[cfg(test)]
pub(crate) mod tests;
