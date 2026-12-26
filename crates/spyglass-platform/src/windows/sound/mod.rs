//! Sound through Media Foundation and WASAPI.
mod play;
mod read;
mod write;

pub use play::Player;
pub use read::SoundFile;
pub use write::M4a;

use std::marker::PhantomData;
use windows::Win32::{
    Media::MediaFoundation::{
        IMFMediaType, MFCreateMediaType, MFMediaType_Audio, MFShutdown, MFStartup, MFSTARTUP_FULL,
        MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
        MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_VERSION,
    },
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
};

/// COM and Media Foundation on this thread, for as long as the value lives. It stays on its
/// thread, and it must be dropped after everything that came from them.
struct Ready {
    com: bool,
    _this_thread: PhantomData<*const ()>,
}

impl Ready {
    fn start() -> Result<Self, String> {
        // SAFETY: paired with `CoUninitialize` in `drop`, on the same thread. A thread that already
        // uses COM in another way refuses, and works as well.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        // SAFETY: counted; paired with `MFShutdown` in `drop`.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
            .map_err(|e| format!("Windows Media Foundation is not available: {e}"))?;
        Ok(Self {
            com,
            _this_thread: PhantomData,
        })
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        // SAFETY: both were started by `start` on this thread.
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

fn audio_type(
    subtype: windows::core::GUID,
    rate: u32,
    channels: u16,
    bits: u32,
) -> windows::core::Result<IMFMediaType> {
    // SAFETY: a new media type, and keys that live through each call.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(channels))?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, u32::from(channels) * bits / 8)?;
        Ok(kind)
    }
}
