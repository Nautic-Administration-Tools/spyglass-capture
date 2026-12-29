//! Starting at sign-in. On Windows: one value in the `Run` key of the user, and the mark that Task
//! Manager leaves when the user switched it off there.
use anyhow::Result;

pub trait SignInStart: Send + Sync {
    /// The command line that is stored for us, if any.
    fn entry(&self) -> Result<Option<String>>;
    fn set_entry(&self, command: &str) -> Result<()>;
    /// Removes only our own entry. Fine when there is none.
    fn remove_entry(&self) -> Result<()>;
    /// The user switched it off in Task Manager or in the settings of the system.
    fn disabled_by_user(&self) -> Result<bool>;
    /// Takes that back. Only after the user asked for the start again.
    fn enable(&self) -> Result<()>;
}

/// `None` where this is not available yet.
pub fn sign_in_start() -> Option<Box<dyn SignInStart>> {
    #[cfg(windows)]
    return Some(match spyglass_core::paths::from_store() {
        true => Box::new(store::Task),
        false => Box::new(windows_run::Run::of_the_user()),
    });
    #[cfg(not(windows))]
    None
}

/// Windows started this program at sign-in. Only for the package of the Store, whose entry cannot
/// hold a command line.
pub fn started_at_sign_in() -> bool {
    #[cfg(windows)]
    return spyglass_core::paths::from_store() && store::started_at_sign_in();
    #[cfg(not(windows))]
    false
}

/// The task in the manifest of the package, see `installer/store/AppxManifest.xml`.
#[cfg(windows)]
mod store {
    use super::SignInStart;
    use anyhow::{ensure, Context, Result};
    use windows::core::h;
    use windows::ApplicationModel::{
        Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState,
    };

    pub(super) struct Task;

    fn task() -> Result<StartupTask> {
        StartupTask::GetAsync(h!("SpyglassStart"))
            .and_then(|work| work.join())
            .context("Windows did not give the start-up setting")
    }

    fn state() -> Result<StartupTaskState> {
        Ok(task()?.State()?)
    }

    /// Windows does not ask the user again for a desktop program.
    fn turn_on() -> Result<StartupTaskState> {
        task()?
            .RequestEnableAsync()
            .and_then(|work| work.join())
            .context("Windows did not change the start-up setting")
    }

    fn is_off_by_user(state: StartupTaskState) -> bool {
        state == StartupTaskState::DisabledByUser || state == StartupTaskState::DisabledByPolicy
    }

    impl SignInStart for Task {
        /// The manifest holds the program, so the entry is always for this one.
        fn entry(&self) -> Result<Option<String>> {
            if state()? == StartupTaskState::Disabled {
                return Ok(None);
            }
            let program = std::env::current_exe()?;
            Ok(Some(format!("\"{}\" --background", program.display())))
        }

        fn set_entry(&self, _command: &str) -> Result<()> {
            turn_on().map(|_| ())
        }

        fn remove_entry(&self) -> Result<()> {
            task()?.Disable()?;
            Ok(())
        }

        fn disabled_by_user(&self) -> Result<bool> {
            Ok(is_off_by_user(state()?))
        }

        /// Only the user can take back an "off" in Task Manager.
        fn enable(&self) -> Result<()> {
            ensure!(
                !is_off_by_user(turn_on()?),
                "It is switched off in the Windows settings, under Apps, Startup"
            );
            Ok(())
        }
    }

    pub(super) fn started_at_sign_in() -> bool {
        let how = AppInstance::GetActivatedEventArgs().and_then(|how| how.Kind());
        how.is_ok_and(|kind| kind == ActivationKind::StartupTask)
    }
}

#[cfg(windows)]
mod windows_run {
    use super::SignInStart;
    use anyhow::{Context, Result};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, WIN32_ERROR};
    use windows::Win32::System::Registry::*;

    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const APPROVED: PCWSTR =
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
    const NAME: PCWSTR = w!("Spyglass Capture");

    /// `root` is the registry of the user. Tests give a private registry file.
    pub(super) struct Run {
        root: HKEY,
    }

    // SAFETY: a registry handle may be used from every thread.
    unsafe impl Send for Run {}
    // SAFETY: as above.
    unsafe impl Sync for Run {}

    impl Run {
        pub(super) fn of_the_user() -> Self {
            Self {
                root: HKEY_CURRENT_USER,
            }
        }

        /// The raw value, or `None` when there is none.
        fn read(&self, key: PCWSTR, types: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>> {
            let mut buffer = vec![0u8; 512];
            loop {
                let mut size = buffer.len() as u32;
                // SAFETY: `size` states the room of `buffer` in bytes.
                let result = unsafe {
                    RegGetValueW(
                        self.root,
                        key,
                        NAME,
                        types,
                        None,
                        Some(buffer.as_mut_ptr().cast()),
                        Some(&mut size),
                    )
                };
                match result {
                    ERROR_FILE_NOT_FOUND => return Ok(None),
                    ERROR_MORE_DATA if buffer.len() < 1 << 17 => buffer.resize(buffer.len() * 4, 0),
                    _ => {
                        check(result).context("Windows did not give the start-up setting")?;
                        buffer.truncate(size as usize);
                        return Ok(Some(buffer));
                    }
                }
            }
        }

        fn delete(&self, key: PCWSTR) -> Result<()> {
            // SAFETY: constant, zero-terminated names.
            let result = unsafe { RegDeleteKeyValueW(self.root, key, NAME) };
            if result == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            check(result).context("Windows did not change the start-up setting")
        }
    }

    impl SignInStart for Run {
        fn entry(&self) -> Result<Option<String>> {
            let Some(bytes) = self.read(RUN, RRF_RT_REG_SZ)? else {
                return Ok(None);
            };
            let wide: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes(*p))
                .take_while(|c| *c != 0)
                .collect();
            Ok(Some(String::from_utf16_lossy(&wide)))
        }

        fn set_entry(&self, command: &str) -> Result<()> {
            let wide: Vec<u16> = command.encode_utf16().chain([0]).collect();
            // SAFETY: the pointer and the size in bytes describe `wide`, which ends with a zero.
            let result = unsafe {
                RegSetKeyValueW(
                    self.root,
                    RUN,
                    NAME,
                    REG_SZ.0,
                    Some(wide.as_ptr().cast()),
                    (wide.len() * 2) as u32,
                )
            };
            check(result).context("Windows did not change the start-up setting")
        }

        fn remove_entry(&self) -> Result<()> {
            self.delete(RUN)
        }

        fn disabled_by_user(&self) -> Result<bool> {
            // An odd first byte means off: 3 is what Task Manager writes, 2 and 6 mean on.
            let mark = self.read(APPROVED, RRF_RT_REG_BINARY)?;
            Ok(mark.is_some_and(|m| m.first().is_some_and(|b| b & 1 == 1)))
        }

        fn enable(&self) -> Result<()> {
            // Without a mark Windows starts the entry.
            self.delete(APPROVED)
        }
    }

    fn check(result: WIN32_ERROR) -> Result<()> {
        Ok(result.ok()?)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::windows::ffi::OsStrExt;

        /// Writes to a registry file of its own, never to the user's registry.
        #[test]
        fn the_entry_and_the_mark_of_task_manager_in_a_private_registry_file() {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("private.dat");
            let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
            let mut root = HKEY::default();
            // SAFETY: the path is zero-terminated and `root` receives the handle.
            let loaded = unsafe {
                RegLoadAppKeyW(
                    PCWSTR(path.as_ptr()),
                    &mut root,
                    KEY_ALL_ACCESS.0,
                    REG_PROCESS_APPKEY,
                    None,
                )
            };
            check(loaded).unwrap();
            let run = Run { root };
            assert_eq!(run.entry().unwrap(), None);
            run.remove_entry().unwrap();
            let long = format!("\"C:\\{}\\spyglass.exe\" --background", "é".repeat(400));
            run.set_entry(&long).unwrap();
            assert_eq!(run.entry().unwrap(), Some(long));

            assert!(!run.disabled_by_user().unwrap());
            for (first, off) in [(2u8, false), (3, true), (6, false)] {
                let mut mark = [0u8; 12];
                mark[0] = first;
                // SAFETY: the pointer and the size describe `mark`.
                let written = unsafe {
                    RegSetKeyValueW(
                        root,
                        APPROVED,
                        NAME,
                        REG_BINARY.0,
                        Some(mark.as_ptr().cast()),
                        12,
                    )
                };
                check(written).unwrap();
                assert_eq!(run.disabled_by_user().unwrap(), off, "{first}");
            }
            run.enable().unwrap();
            run.enable().unwrap();
            assert!(!run.disabled_by_user().unwrap());
            run.remove_entry().unwrap();
            assert_eq!(run.entry().unwrap(), None);
            // SAFETY: opened above.
            let _ = unsafe { RegCloseKey(root) };
        }
    }
}
