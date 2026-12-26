//! Recording with Windows.Graphics.Capture, WASAPI and Media Foundation.
#[cfg(feature = "bench")]
mod bench;
mod camera;
mod card;
mod codec;
mod device;
mod loopback;
mod probe;
mod programs;
mod screen;
mod sound;
mod system;
mod writer;

#[cfg(test)]
mod live;

#[cfg(feature = "bench")]
pub use bench::{made_up_film, made_up_pictures, page, usage};
pub use camera::{cameras, open_camera};
pub use card::{CardFilm, Shape};
pub use probe::probe;
pub use screen::ScreenPictures;
pub use system::SystemSound;
pub use writer::Writer;

use crate::recording::{Clock, SECOND};
use anyhow::{Context, Result};
use windows::Win32::{
    Media::MediaFoundation::{MFStartup, MFSTARTUP_FULL, MF_VERSION},
    System::{
        Com::{CoInitializeEx, COINIT_MULTITHREADED},
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
};

/// Call it once on the thread that records, before anything else here.
pub fn prepare_recording() -> Result<()> {
    // SAFETY: no arguments that could be invalid. A second call only counts up.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .context("Windows could not be prepared for recording")?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
            .context("Windows Media Foundation is not available")?;
    }
    Ok(())
}

/// The clock of the capture system.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        let (mut ticks, mut rate) = (0i64, 0i64);
        // SAFETY: both pointers are to locals. These calls cannot fail on a supported Windows.
        unsafe {
            let _ = QueryPerformanceCounter(&mut ticks);
            let _ = QueryPerformanceFrequency(&mut rate);
        }
        (i128::from(ticks) * i128::from(SECOND) / i128::from(rate.max(1))) as i64
    }
}
