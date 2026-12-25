//! Limits that Windows enforces on the worker, whatever the worker itself does.
//!
//! This is the only file outside `spyglass-platform` that calls the operating system for this
//! crate: see docs/architecture.md. The limits do not cover files and the network.
use std::{io, process::Child};

/// For the program itself, its threads and the prepared form of a small module.
const BASE: u64 = 256 << 20;
/// A prepared module needs several times the memory of its file.
const PER_MODULE_BYTE: u64 = 24;

/// The memory a request may need. `image` is the size of the pixels, which exist twice.
pub fn budget(image: usize, module: usize, effect: u32) -> u64 {
    BASE + 2 * image as u64 + PER_MODULE_BYTE * module as u64 + effect as u64
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;

    /// Windows ends the worker when this is closed, so also when Spyglass is ended by force.
    pub struct Confined(OwnedHandle);

    impl Confined {
        /// Call it before the worker gets any data. It then cannot start other programs, open
        /// the clipboard or use windows of others.
        pub fn new(child: &Child) -> io::Result<Self> {
            // SAFETY: no attributes and no name. The handle is checked, and owned from here on.
            let job = unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                Self(OwnedHandle::from_raw_handle(job))
            };
            job.allow(BASE)?;
            let screen = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                    | JOB_OBJECT_UILIMIT_EXITWINDOWS
                    | JOB_OBJECT_UILIMIT_GLOBALATOMS
                    | JOB_OBJECT_UILIMIT_HANDLES
                    | JOB_OBJECT_UILIMIT_READCLIPBOARD
                    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
            };
            job.set(JobObjectBasicUIRestrictions, &screen)?;
            // SAFETY: both handles are open for the whole call.
            match unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), child.as_raw_handle()) }
            {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(job),
            }
        }

        /// Sets the memory limit. A request for more fails inside the worker.
        pub fn allow(&self, bytes: u64) -> io::Result<()> {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = usize::try_from(bytes).unwrap_or(usize::MAX);
            self.set(JobObjectExtendedLimitInformation, &limits)
        }

        fn set<T>(&self, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
            // SAFETY: `value` is the structure that belongs to `class`, with its real size.
            let done = unsafe {
                SetInformationJobObject(
                    self.0.as_raw_handle(),
                    class,
                    std::ptr::from_ref(value).cast(),
                    size_of::<T>() as u32,
                )
            };
            match done {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::*;

    /// Nothing yet on other systems.
    pub struct Confined;

    impl Confined {
        pub fn new(_: &Child) -> io::Result<Self> {
            Ok(Self)
        }
        pub fn allow(&self, _: u64) -> io::Result<()> {
            Ok(())
        }
    }
}

pub use system::Confined;
