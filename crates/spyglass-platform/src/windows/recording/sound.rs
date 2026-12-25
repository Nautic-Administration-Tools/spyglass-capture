//! A WASAPI capture stream, as 16-bit stereo at 48 kHz. Windows converts from whatever the device
//! uses.
use crate::recording::{stamp, Clock, Flow, Packet, Sound, SECOND, SOUND_RATE};
use anyhow::{Context, Result};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Media::Audio::{
            IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVE_FORMAT_PCM,
        },
        System::Com::CLSCTX_ALL,
    },
};

pub(super) const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: WAVE_FORMAT_PCM as u16,
    nChannels: 2,
    nSamplesPerSec: SOUND_RATE,
    nAvgBytesPerSec: SOUND_RATE * 4,
    nBlockAlign: 4,
    wBitsPerSample: 16,
    cbSize: 0,
};

pub(super) const CONVERT: u32 =
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

pub(super) struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// Kept open while the stream lives, for streams that must have one.
    event: Option<HANDLE>,
    end: Option<i64>,
}

impl Stream {
    pub fn device(devices: &IMMDeviceEnumerator, flow: Flow, id: &str) -> Result<Self> {
        let loopback = match flow {
            Flow::Speakers => AUDCLNT_STREAMFLAGS_LOOPBACK,
            Flow::Microphone => 0,
        };
        // SAFETY: COM is initialised by `prepare_recording`, and the id and format live through
        // each call.
        unsafe {
            let device = devices
                .GetDevice(&HSTRING::from(id))
                .context("The sound device was not found")?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                loopback | CONVERT,
                SECOND,
                0,
                &FORMAT,
                None,
            )?;
            Self::start(client, None)
        }
    }

    /// # Safety
    /// `client` must be initialised with `FORMAT`. `event` is owned by the stream from here on.
    pub unsafe fn start(client: IAudioClient, event: Option<HANDLE>) -> Result<Self> {
        let started = client.GetService::<IAudioCaptureClient>().and_then(|c| {
            client.Start()?;
            Ok(c)
        });
        match started {
            Ok(capture) => Ok(Self {
                client,
                capture,
                event,
                end: None,
            }),
            Err(e) => {
                if let Some(event) = event {
                    let _ = CloseHandle(event);
                }
                Err(e.into())
            }
        }
    }
}

impl Sound for Stream {
    fn read(&mut self) -> Result<Option<Packet>> {
        let mut packet = Packet::default();
        Ok(self.read_into(&mut packet)?.then_some(packet))
    }

    fn read_into(&mut self, packet: &mut Packet) -> Result<bool> {
        // SAFETY: the buffer is valid for `frames` frames of 4 bytes until `ReleaseBuffer`.
        unsafe {
            if self.capture.GetNextPacketSize()? == 0 {
                return Ok(false);
            }
            let (mut data, mut frames, mut flags, mut time) =
                (std::ptr::null_mut(), 0u32, 0u32, 0u64);
            self.capture
                .GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut time))?;
            let count = frames as usize * 2;
            packet.samples.clear();
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                packet.samples.resize(count, 0);
            } else {
                let heard = std::slice::from_raw_parts(data.cast::<i16>(), count);
                packet.samples.extend_from_slice(heard);
            }
            self.capture.ReleaseBuffer(frames)?;
            let good = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0;
            let length = i64::from(frames) * SECOND / i64::from(SOUND_RATE);
            let time = stamp(
                good.then_some(time as i64),
                super::SystemClock.now(),
                length,
                self.end,
            );
            self.end = Some(time + length);
            packet.time = time;
            Ok(true)
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the client is alive. Stopping twice is harmless.
        let _ = unsafe { self.client.Stop() };
        if let Some(event) = self.event {
            // SAFETY: the stream owns the handle, and the client is stopped.
            let _ = unsafe { CloseHandle(event) };
        }
    }
}
