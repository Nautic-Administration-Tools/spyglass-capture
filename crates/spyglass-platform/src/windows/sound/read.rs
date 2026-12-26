//! The sound of a file as 32-bit samples, at the rate and channels of the caller. The source
//! reader of Media Foundation decodes and converts.
use super::{audio_type, Ready};
use std::path::Path;
use windows::{
    core::{GUID, HSTRING},
    Win32::{
        Media::MediaFoundation::{
            IMFAttributes, IMFSample, IMFSourceReader, MFAudioFormat_Float,
            MFCreateSourceReaderFromURL, MF_PD_DURATION, MF_SOURCE_READERF_ENDOFSTREAM,
            MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
            MF_SOURCE_READER_MEDIASOURCE,
        },
        System::Com::StructuredStorage::PROPVARIANT,
    },
};

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
/// Units of 100 ns in a second.
const SECOND: i64 = 10_000_000;

pub struct SoundFile {
    // Dropped in this order: the reader before Media Foundation.
    reader: IMFSourceReader,
    _ready: Ready,
    rate: u32,
    channels: u16,
    length_ms: u64,
    /// Where a seek wants to be, until the first stretch after it came.
    target: Option<i64>,
    /// Frames to drop before that place.
    skip: u64,
}

impl SoundFile {
    pub fn open(path: &Path, rate: u32, channels: u16) -> Result<Self, String> {
        let ready = Ready::start()?;
        let cannot = |e| format!("This file cannot be read as sound: {e}");
        if !path.is_file() {
            return Err("The file is not there".into());
        }
        // SAFETY: all pointers are to locals that live through each call.
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None::<&IMFAttributes>)
                .map_err(cannot)?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(cannot)?;
            if reader.SetStreamSelection(AUDIO, true).is_err()
                || reader.GetNativeMediaType(AUDIO, 0).is_err()
            {
                return Err("This file has no sound".into());
            }
            let kind = audio_type(MFAudioFormat_Float, rate, channels, 32).map_err(cannot)?;
            reader
                .SetCurrentMediaType(AUDIO, None, &kind)
                .map_err(cannot)?;
            let duration = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .and_then(|d| u64::try_from(&d).ok());
            Ok(Self {
                reader,
                _ready: ready,
                rate,
                channels,
                length_ms: duration.unwrap_or(0) / 10_000,
                target: None,
                skip: 0,
            })
        }
    }

    /// What the file says. 0 when it does not say.
    pub fn length_ms(&self) -> u64 {
        self.length_ms
    }

    pub fn seek(&mut self, ms: u64) -> Result<(), String> {
        let at = i64::try_from(ms).map_or(i64::MAX, |ms| ms.saturating_mul(10_000));
        let value = PROPVARIANT::from(at);
        // SAFETY: a time in 100 ns, which is what the zero format means.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &value) }
            .map_err(|e| format!("This place in the file cannot be reached: {e}"))?;
        // Windows lands a little before the place; the rest is dropped while reading.
        (self.target, self.skip) = (Some(at), 0);
        Ok(())
    }

    /// The next samples, alternating between the channels. `None` at the end.
    pub fn read(&mut self) -> Result<Option<Vec<f32>>, String> {
        let cannot = |e| format!("The file stopped being readable: {e}");
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            // SAFETY: the out pointers are locals.
            unsafe {
                self.reader.ReadSample(
                    AUDIO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut time),
                    Some(&mut sample),
                )
            }
            .map_err(cannot)?;
            let ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            let Some(sample) = sample else {
                if ended {
                    return Ok(None);
                }
                continue;
            };
            let mut samples = floats(&sample).map_err(cannot)?;
            if let Some(target) = self.target.take() {
                let early = i128::from((target - time).max(0));
                let second = i128::from(SECOND);
                self.skip = ((early * i128::from(self.rate) + second / 2) / second) as u64;
            }
            let channels = usize::from(self.channels);
            let drop = (self.skip as usize).min(samples.len() / channels);
            self.skip -= drop as u64;
            samples.drain(..drop * channels);
            if !samples.is_empty() {
                return Ok(Some(samples));
            }
        }
    }
}

fn floats(sample: &IMFSample) -> windows::core::Result<Vec<f32>> {
    // SAFETY: the locked memory holds `length` bytes until it is unlocked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut data, None, Some(&mut length))?;
        let bytes = std::slice::from_raw_parts(data, length as usize);
        let samples = bytes.as_chunks::<4>().0.iter();
        let samples = samples.map(|b| f32::from_le_bytes(*b)).collect();
        buffer.Unlock()?;
        Ok(samples)
    }
}
