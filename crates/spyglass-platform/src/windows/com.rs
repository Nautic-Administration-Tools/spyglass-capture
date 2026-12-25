//! COM on the current thread.
use anyhow::{Context, Result};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};

/// Lasts as long as the value lives. Drop everything that came from COM first.
pub struct Com;

impl Com {
    /// `what` says what Windows could not prepare when it fails.
    pub fn start(what: &'static str) -> Result<Self> {
        // SAFETY: paired with `CoUninitialize` in `drop`, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .with_context(|| format!("Windows could not prepare {what}"))?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: this thread initialised COM in `start`.
        unsafe { CoUninitialize() };
    }
}
