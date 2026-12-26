//! What the background work asks from Windows: programs that end with their parent, how much of the
//! computer they may take, and whether there is room and power for it.
use crate::work::{Power, Share};
use std::{
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        JobObjects::*,
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
            BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS,
            NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        },
    },
};

/// Windows ends every program in it when it is closed, so also when this process is ended by force.
pub struct Together(OwnedHandle);

impl Together {
    pub fn new() -> io::Result<Self> {
        // SAFETY: no attributes and no name. The handle is owned from here on.
        let this = unsafe {
            let job = CreateJobObjectW(None, None)?;
            Self(OwnedHandle::from_raw_handle(job.0))
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        // SAFETY: the structure belongs to this class, with its real size.
        unsafe {
            SetInformationJobObject(
                HANDLE(this.0.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            )?;
        }
        Ok(this)
    }

    /// Starts a program without a window of its own, inside this group.
    pub fn start(&self, command: &mut Command, share: Share) -> io::Result<Child> {
        let mut child = command.creation_flags(CREATE_NO_WINDOW.0).spawn()?;
        let process = HANDLE(child.as_raw_handle());
        // SAFETY: both handles are open for the whole call.
        let joined = unsafe { AssignProcessToJobObject(HANDLE(self.0.as_raw_handle()), process) };
        if let Err(error) = joined {
            // Outside the group it could stay behind.
            let _ = child.kill();
            return Err(error.into());
        }
        set_share(process, share);
        Ok(child)
    }
}

/// Not every Windows knows efficiency mode, and work with too much power is better than none.
fn set_share(process: HANDLE, share: Share) {
    let (class, slow) = match share {
        Share::Quiet => (
            IDLE_PRIORITY_CLASS,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        ),
        Share::Balanced => (BELOW_NORMAL_PRIORITY_CLASS, 0),
        Share::Full => (NORMAL_PRIORITY_CLASS, 0),
    };
    let throttle = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: slow,
    };
    // SAFETY: an open process, and the structure that belongs to this class with its real size.
    unsafe {
        let _ = SetPriorityClass(process, class);
        let _ = SetProcessInformation(
            process,
            ProcessPowerThrottling,
            std::ptr::from_ref(&throttle).cast(),
            size_of_val(&throttle) as u32,
        );
    }
}

pub fn take_share(share: Share) {
    // SAFETY: this handle always means the process itself.
    set_share(unsafe { GetCurrentProcess() }, share);
}

/// `free` is what can be taken without pushing others out. `most` counts what Windows can still
/// promise, with the paging file: a program that asks for more fails.
#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub free: u64,
    pub most: u64,
}

pub fn memory() -> Memory {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure knows its own size.
    match unsafe { GlobalMemoryStatusEx(&mut status) } {
        Ok(()) => Memory {
            free: status.ullAvailPhys,
            most: status.ullAvailPageFile,
        },
        Err(_) => Memory {
            free: u64::MAX,
            most: u64::MAX,
        },
    }
}

/// The private memory of a program that was started here.
pub fn memory_of(child: &Child) -> u64 {
    let mut found = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&found) as u32;
    let into = std::ptr::from_mut(&mut found).cast::<PROCESS_MEMORY_COUNTERS>();
    // SAFETY: the larger structure starts with the smaller one, and its real size is given.
    let read = unsafe { K32GetProcessMemoryInfo(HANDLE(child.as_raw_handle()), into, size) };
    if read.as_bool() {
        found.PrivateUsage as u64
    } else {
        0
    }
}

pub fn power() -> Power {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a plain structure to fill.
    match unsafe { GetSystemPowerStatus(&mut status) } {
        Ok(()) if status.ACLineStatus == 0 => Power::Battery,
        _ => Power::Mains,
    }
}

/// What this user can still write on the disk of a folder.
pub fn free_disk(folder: &std::path::Path) -> u64 {
    let mut free = 0;
    let folder = windows::core::HSTRING::from(folder);
    // SAFETY: the name outlives the call, and the other numbers are not asked for.
    match unsafe { GetDiskFreeSpaceExW(&folder, Some(&mut free), None, None) } {
        Ok(()) => free,
        Err(_) => u64::MAX,
    }
}
