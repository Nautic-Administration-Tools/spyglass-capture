//! `FindFirstChangeNotification` for each folder. One thread opens the folders of this computer and
//! waits for them. Every network share has a thread of its own, because a share that does not answer
//! can hold a thread for minutes.
use crate::watch::Folder;
use spyglass_core::log;
use std::{
    collections::BTreeMap,
    io,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, Prefix},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    GetDriveTypeW, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

/// How long before a folder that is not there is looked for again.
const RETRY: Duration = Duration::from_secs(60);
/// A folder that never becomes quiet is told anyway after this.
const AT_LATEST: Duration = Duration::from_secs(30);
/// Windows waits for at most 64 things, and one of them says stop. More folders than this get more threads.
const MOST: usize = 63;

/// Set once, to say that the watching ends. Every thread holds it, and the last one closes it.
struct Stop(isize);

impl Stop {
    fn new() -> io::Result<Self> {
        // SAFETY: an unnamed event without special rights.
        let event = unsafe { CreateEventW(None, true, false, None) }?;
        Ok(Self(event.0 as isize))
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        // SAFETY: nobody else has the event any more.
        let _ = unsafe { CloseHandle(handle(self.0)) };
    }
}

/// How folders are told apart and opened. Tests have a share that does not answer.
#[derive(Clone, Copy)]
pub(crate) struct Ways {
    pub share_of: fn(&Path) -> Option<String>,
    pub open: fn(&Path) -> Option<isize>,
    pub retry: Duration,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            share_of,
            open,
            retry: RETRY,
        }
    }
}

/// Watching ends when this is dropped.
pub struct Watch {
    stop: Arc<Stop>,
}

impl Watch {
    /// Returns at once: the folders are opened by the threads of the watch. Every folder that is
    /// there is told once when its watching begins, for what came before that. `changed` runs on
    /// those threads, one at a time.
    pub fn start(
        folders: Vec<Folder>,
        changed: impl FnMut(&Path) + Send + 'static,
    ) -> io::Result<Self> {
        Self::with(folders, Ways::default(), changed)
    }

    pub(crate) fn with(
        folders: Vec<Folder>,
        ways: Ways,
        changed: impl FnMut(&Path) + Send + 'static,
    ) -> io::Result<Self> {
        // When a thread cannot start, dropping this ends the others.
        let watch = Self {
            stop: Arc::new(Stop::new()?),
        };
        let changed = Arc::new(Mutex::new(changed));
        let tell = move |path: &Path| {
            let mut changed = changed.lock().unwrap_or_else(PoisonError::into_inner);
            (*changed)(path);
        };
        for group in groups(folders, ways.share_of) {
            let (stop, tell) = (watch.stop.clone(), tell.clone());
            std::thread::Builder::new()
                .name("folder watch".into())
                .stack_size(128 * 1024)
                .spawn(move || run(&stop, group, ways, tell))?;
        }
        Ok(watch)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the event is open as long as `stop` is there.
        let _ = unsafe { SetEvent(handle(self.stop.0)) };
    }
}

/// One group for each thread: this computer first, then every share. A share that does not answer
/// stops no other folder.
fn groups(folders: Vec<Folder>, share_of: fn(&Path) -> Option<String>) -> Vec<Vec<Folder>> {
    let mut shares: BTreeMap<Option<String>, Vec<Folder>> = BTreeMap::new();
    for folder in folders {
        shares
            .entry(share_of(&folder.path))
            .or_default()
            .push(folder);
    }
    shares
        .into_values()
        .flat_map(|all| all.chunks(MOST).map(<[Folder]>::to_vec).collect::<Vec<_>>())
        .collect()
}

/// The share or the network drive that a path is on. `None`: it is on this computer. Nothing is asked
/// of the other computer.
pub(crate) fn share_of(path: &Path) -> Option<String> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let name = Path::new(server).join(share);
            Some(name.to_string_lossy().to_lowercase())
        }
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            /// `DRIVE_REMOTE`, which the `windows` crate keeps with other things.
            const REMOTE: u32 = 4;
            let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: the path ends with a zero.
            let kind = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
            (kind == REMOTE).then(|| char::from(letter).to_lowercase().to_string())
        }
        _ => None,
    }
}

fn handle(value: isize) -> HANDLE {
    HANDLE(value as *mut _)
}

struct Watched {
    folder: Folder,
    notice: Option<isize>,
    /// When to tell, and since when something waits to be told.
    due: Option<(Instant, Instant)>,
}

fn open(path: &Path) -> Option<isize> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let what = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE;
    // SAFETY: the path ends with a zero.
    let notice = unsafe { FindFirstChangeNotificationW(PCWSTR(path.as_ptr()), false, what) };
    let notice = notice.ok().filter(|h| !h.is_invalid());
    notice.map(|h| h.0 as isize)
}

impl Watched {
    /// Some file systems, such as those of small servers, tell no changes. Such a folder is told once.
    fn first(folder: Folder, ways: Ways) -> Self {
        let notice = (ways.open)(&folder.path);
        let now = Instant::now();
        let is_there = notice.is_some() || folder.path.is_dir();
        Self {
            folder,
            notice,
            due: is_there.then_some((now, now)),
        }
    }

    fn close(&mut self) {
        if let Some(notice) = self.notice.take() {
            // SAFETY: from `FindFirstChangeNotificationW`, and closed once.
            let _ = unsafe { FindCloseChangeNotification(handle(notice)) };
        }
    }

    fn changed(&mut self, now: Instant) {
        let since = self.due.map_or(now, |(_, since)| since);
        let due = (now + self.folder.quiet).min(since + AT_LATEST);
        self.due = Some((due, since));
    }
}

fn run(stop: &Stop, folders: Vec<Folder>, ways: Ways, changed: impl Fn(&Path)) {
    let retry = ways.retry;
    let open = |folder| Watched::first(folder, ways);
    let mut watched: Vec<Watched> = folders.into_iter().map(open).collect();
    let mut look_again = Instant::now() + retry;
    loop {
        let now = Instant::now();
        if now >= look_again {
            for w in watched.iter_mut().filter(|w| w.notice.is_none()) {
                w.notice = (ways.open)(&w.folder.path);
                // It came back, so files can have come while nobody watched.
                if w.notice.is_some() {
                    w.changed(now);
                }
            }
            look_again = now + retry;
        }
        for w in &mut watched {
            if w.due.is_some_and(|(due, _)| now >= due) {
                w.due = None;
                changed(&w.folder.path);
            }
        }
        let open: Vec<usize> = (0..watched.len())
            .filter(|i| watched[*i].notice.is_some())
            .collect();
        let mut handles = vec![handle(stop.0)];
        handles.extend(open.iter().filter_map(|i| watched[*i].notice).map(handle));
        let missing = (open.len() < watched.len()).then_some(look_again);
        let next = watched.iter().filter_map(|w| w.due.map(|d| d.0));
        let next = next.chain(missing).min();
        let wait = next.map_or(INFINITE, |next| {
            let left = next.saturating_duration_since(Instant::now());
            left.as_millis().min(u128::from(INFINITE - 1)) as u32 + 1
        });
        // SAFETY: all handles are open.
        let woke = unsafe { WaitForMultipleObjects(&handles, false, wait) };
        if woke == WAIT_FAILED {
            log::failed("Watching folders", io::Error::last_os_error());
            break;
        }
        if woke == WAIT_OBJECT_0 {
            break;
        }
        let index = woke.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        let Some(w) = index
            .checked_sub(1)
            .and_then(|i| open.get(i))
            .map(|i| &mut watched[*i])
        else {
            continue;
        };
        let now = Instant::now();
        w.changed(now);
        // SAFETY: the handle is open. A folder that was removed must not wake again and again.
        let goes_on = w.folder.path.is_dir()
            && w.notice
                .is_some_and(|n| unsafe { FindNextChangeNotification(handle(n)) }.is_ok());
        if !goes_on {
            w.close();
            look_again = now + retry;
        }
    }
    watched.iter_mut().for_each(Watched::close);
}
