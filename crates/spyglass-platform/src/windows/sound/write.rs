//! AAC in an M4A file, through the sink writer of Media Foundation.
use super::{audio_type, Ready};
use crate::sound::{CHANNELS, RATE};
use std::path::Path;
use windows::{
    core::HSTRING,
    Win32::Media::MediaFoundation::{
        IMFAttributes, IMFByteStream, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM,
        MFCreateAttributes, MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL,
        MFTranscodeContainerType_MPEG4, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
        MF_TRANSCODE_CONTAINERTYPE,
    },
};

/// 192 kbit/s, the best that the encoder of Windows offers.
const BYTES_PER_SECOND: u32 = 24_000;

pub struct M4a {
    // Dropped in this order: the writer before Media Foundation.
    writer: IMFSinkWriter,
    _ready: Ready,
    stream: u32,
    frames: u64,
}

fn cannot(error: windows::core::Error) -> String {
    format!("The file could not be written: {error}")
}

impl M4a {
    pub fn create(path: &Path) -> Result<Self, String> {
        let ready = Ready::start()?;
        // SAFETY: all pointers are to locals that live through each call.
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 1).map_err(cannot)?;
            let attributes = attributes.ok_or("Media Foundation gave no settings")?;
            attributes
                .SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)
                .map_err(cannot)?;
            let writer = MFCreateSinkWriterFromURL(
                &HSTRING::from(path),
                None::<&IMFByteStream>,
                &attributes,
            )
            .map_err(cannot)?;
            let out = audio_type(MFAudioFormat_AAC, RATE, CHANNELS, 16).map_err(cannot)?;
            out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, BYTES_PER_SECOND)
                .map_err(cannot)?;
            let input = audio_type(MFAudioFormat_PCM, RATE, CHANNELS, 16).map_err(cannot)?;
            input
                .SetUINT32(
                    &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                    RATE * u32::from(CHANNELS) * 2,
                )
                .map_err(cannot)?;
            let stream = writer.AddStream(&out).map_err(cannot)?;
            writer
                .SetInputMediaType(stream, &input, None::<&IMFAttributes>)
                .map_err(|e| format!("This computer has no AAC encoder: {e}"))?;
            writer.BeginWriting().map_err(cannot)?;
            Ok(Self {
                writer,
                _ready: ready,
                stream,
                frames: 0,
            })
        }
    }

    pub fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        if samples.is_empty() {
            return Ok(());
        }
        let frames = (samples.len() / usize::from(CHANNELS)) as u64;
        let length = u32::try_from(samples.len() * 2).map_err(|_| "Too much at once")?;
        let time = |frames: u64| (frames * 10_000_000 / u64::from(RATE)) as i64;
        // SAFETY: the locked memory holds `length` bytes, two for each sample, until unlocked.
        unsafe {
            let buffer = MFCreateMemoryBuffer(length).map_err(cannot)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None).map_err(cannot)?;
            for (i, sample) in samples.iter().enumerate() {
                let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
                data.add(i * 2)
                    .cast::<[u8; 2]>()
                    .write_unaligned(value.to_le_bytes());
            }
            buffer.Unlock().map_err(cannot)?;
            buffer.SetCurrentLength(length).map_err(cannot)?;
            let sample = MFCreateSample().map_err(cannot)?;
            sample.AddBuffer(&buffer).map_err(cannot)?;
            sample.SetSampleTime(time(self.frames)).map_err(cannot)?;
            sample
                .SetSampleDuration(time(self.frames + frames) - time(self.frames))
                .map_err(cannot)?;
            self.writer
                .WriteSample(self.stream, &sample)
                .map_err(cannot)?;
        }
        self.frames += frames;
        Ok(())
    }

    pub fn finish(self) -> Result<(), String> {
        // SAFETY: the writer is alive and writing has begun.
        unsafe { self.writer.Finalize() }.map_err(cannot)
    }
}
