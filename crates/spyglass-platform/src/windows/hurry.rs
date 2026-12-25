//! Puts a thread before ordinary work of other programs, for the moment the user waits for.
use std::marker::PhantomData;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY,
    THREAD_PRIORITY_HIGHEST,
};

/// Keep it alive only while the user waits. Dropping it brings back the old priority.
pub struct Hurry {
    previous: i32,
    /// The priority belongs to one thread.
    _this_thread: PhantomData<*const ()>,
}

/// Failure is harmless: the work then runs as before.
pub fn hurry() -> Hurry {
    // SAFETY: the pseudo handle of this thread is always valid.
    let previous = unsafe {
        let previous = GetThreadPriority(GetCurrentThread());
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        previous
    };
    Hurry {
        previous,
        _this_thread: PhantomData,
    }
}

impl Drop for Hurry {
    fn drop(&mut self) {
        // SAFETY: as above, on the same thread.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.previous)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_priority_comes_back() {
        // SAFETY: the pseudo handle of this thread is always valid.
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let before = now();
        let hurry = hurry();
        assert_eq!(now(), THREAD_PRIORITY_HIGHEST.0);
        drop(hurry);
        assert_eq!(now(), before);
    }
}
