//! H.264 and AAC in an MP4 file, through the sink writer of Media Foundation. The file is
//! fragmented: it is complete up to the last fragment even when the program stops unexpectedly.
use super::codec;
use crate::recording::{nv12_bytes, nv12_from_bgra, Encoder, Rate, SECOND, SOUND_RATE};
use anyhow::{bail, Context, Result};
use std::path::Path;
use windows::{
    core::{GUID, HSTRING},
    Win32::Media::MediaFoundation::{
        IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType,
        IMFSample, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateAttributes,
        MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL,
        MFMediaType_Audio, MFTranscodeContainerType_FMPEG4, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
        MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
        MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_D3D_MANAGER,
        MF_SINK_WRITER_DISABLE_THROTTLING, MF_SINK_WRITER_STATISTICS, MF_TRANSCODE_CONTAINERTYPE,
    },
};

/// Pictures that wait for the encoder of memory pictures. More would only fill the memory.
const MOST_WAITING: u64 = 6;
/// An encoder that only holds pictures back must not stop the recording, so after this many
/// refusals one goes in.
const MOST_REFUSALS: u32 = 15;

/// # Safety
/// `writer` must be alive and not yet writing.
unsafe fn add_audio(writer: &IMFSinkWriter) -> Result<u32> {
    let numbers = [
        (MF_MT_AUDIO_SAMPLES_PER_SECOND, SOUND_RATE),
        (MF_MT_AUDIO_NUM_CHANNELS, 2),
        (MF_MT_AUDIO_BITS_PER_SAMPLE, 16),
    ];
    let out = kind(MFMediaType_Audio, MFAudioFormat_AAC, &numbers)?;
    out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
    let input = kind(MFMediaType_Audio, MFAudioFormat_PCM, &numbers)?;
    input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
    input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, SOUND_RATE * 4)?;
    let stream = writer.AddStream(&out)?;
    writer
        .SetInputMediaType(stream, &input, None::<&IMFAttributes>)
        .context("This computer has no AAC encoder")?;
    Ok(stream)
}

pub struct Writer {
    writer: IMFSinkWriter,
    video: Option<codec::Video>,
    audio: Option<u32>,
    /// The picture written last, for `repeat`.
    last: Option<IMFMediaBuffer>,
    refusals: u32,
}

pub(super) fn kind(major: GUID, subtype: GUID, numbers: &[(GUID, u32)]) -> Result<IMFMediaType> {
    // SAFETY: a new media type, and keys that live through each call.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &major)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        for (key, value) in numbers {
            kind.SetUINT32(key, *value)?;
        }
        Ok(kind)
    }
}

pub(super) fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

impl Writer {
    /// `width` and `height` must be even. `hardware` allows the encoder of the graphics card.
    /// The pictures come from memory.
    pub fn create(
        path: &Path,
        size: (u32, u32),
        rate: impl Into<Rate>,
        sound: bool,
        hardware: bool,
    ) -> Result<Self> {
        Self::open(path, Some((size, rate.into())), sound, hardware, None)
    }

    /// The pictures are NV12 textures of the device of `manager`.
    pub(super) fn on_card(
        path: &Path,
        size: (u32, u32),
        rate: Rate,
        sound: bool,
        manager: &IMFDXGIDeviceManager,
    ) -> Result<Self> {
        Self::open(path, Some((size, rate)), sound, true, Some(manager))
    }

    /// Sound only, for `.m4a`.
    pub fn audio(path: &Path) -> Result<Self> {
        Self::open(path, None, true, false, None)
    }

    fn open(
        path: &Path,
        picture: Option<((u32, u32), Rate)>,
        sound: bool,
        hardware: bool,
        card: Option<&IMFDXGIDeviceManager>,
    ) -> Result<Self> {
        // SAFETY: all pointers are to locals that live through each call.
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 4)?;
            let attributes = attributes.context("Media Foundation gave no settings")?;
            attributes.SetGUID(
                &MF_TRANSCODE_CONTAINERTYPE,
                &MFTranscodeContainerType_FMPEG4,
            )?;
            attributes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            attributes.SetUINT32(
                &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                u32::from(hardware),
            )?;
            if let Some(manager) = card {
                attributes.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, manager)?;
            }
            let writer = MFCreateSinkWriterFromURL(
                &HSTRING::from(path),
                None::<&IMFByteStream>,
                &attributes,
            )
            .context("The recording file could not be made")?;
            let video = match picture {
                Some((size, rate)) => Some(codec::add_video(&writer, size, rate, card.is_some())?),
                None => None,
            };
            let audio = match sound {
                true => Some(add_audio(&writer)?),
                false => None,
            };
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                video,
                audio,
                last: None,
                refusals: 0,
            })
        }
    }

    /// The name of the video encoder, and whether it is one of the graphics card.
    pub(super) fn encoder(&self) -> Option<(String, bool)> {
        codec::encoder(&self.writer, self.video.as_ref()?.stream)
    }

    /// Writes a sample that holds one picture.
    pub(super) fn put_picture(&mut self, sample: &IMFSample, at: i64, duration: i64) -> Result<()> {
        let video = self.video.as_mut().context("This file holds sound only")?;
        video.before(at)?;
        // SAFETY: the sample is alive, and writing has begun.
        unsafe {
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(duration)?;
            self.writer.WriteSample(video.stream, sample)?;
        }
        Ok(())
    }

    /// The encoder has more pictures to do than it should.
    fn behind(&mut self) -> bool {
        let Some(video) = &self.video else {
            return false;
        };
        let mut numbers = MF_SINK_WRITER_STATISTICS {
            cb: size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
            ..Default::default()
        };
        // SAFETY: the out pointer is a local of the size it says.
        let known = unsafe { self.writer.GetStatistics(video.stream, &mut numbers) };
        let waiting = numbers
            .qwNumSamplesReceived
            .saturating_sub(numbers.qwNumSamplesEncoded);
        let behind = known.is_ok() && waiting > MOST_WAITING && self.refusals < MOST_REFUSALS;
        self.refusals = if behind { self.refusals + 1 } else { 0 };
        behind
    }

    fn put_buffer(&mut self, buffer: &IMFMediaBuffer, at: i64, duration: i64) -> Result<()> {
        // SAFETY: a new sample and a live buffer.
        let sample = unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buffer)?;
            sample
        };
        self.put_picture(&sample, at, duration)
    }
}

/// A media buffer of `length` bytes that `fill` wrote.
fn buffer(length: usize, fill: &mut dyn FnMut(&mut [u8]) -> Result<()>) -> Result<IMFMediaBuffer> {
    let size = u32::try_from(length).context("Too much for one sample")?;
    // SAFETY: the locked memory holds `length` bytes until it is unlocked. Media Foundation does
    // not clear it, so it is cleared here before it is lent out.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::write_bytes(data, 0, length);
        let filled = fill(std::slice::from_raw_parts_mut(data, length));
        buffer.Unlock()?;
        filled?;
        buffer.SetCurrentLength(size)?;
        Ok(buffer)
    }
}

impl Encoder for Writer {
    fn picture(&mut self, bgra: &[u8], at: i64, duration: i64) -> Result<()> {
        let video = self.video.as_ref().context("This file holds sound only")?;
        let (width, height) = (video.size.0 as usize, video.size.1 as usize);
        if bgra.len() < width * height * 4 {
            bail!("The picture is too small");
        }
        let buffer = buffer(nv12_bytes(width, height), &mut |into| {
            nv12_from_bgra(bgra, width * 4, width, into);
            Ok(())
        })?;
        self.put_buffer(&buffer, at, duration)?;
        self.last = Some(buffer);
        Ok(())
    }

    fn picture_with(
        &mut self,
        bytes: usize,
        fill: &mut dyn FnMut(&mut [u8]) -> Result<()>,
        at: i64,
        duration: i64,
    ) -> Result<bool> {
        if self.behind() {
            return Ok(false);
        }
        let buffer = buffer(bytes, fill)?;
        self.put_buffer(&buffer, at, duration)?;
        self.last = Some(buffer);
        Ok(true)
    }

    fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
        match self.last.clone() {
            Some(buffer) if !self.behind() => {
                self.put_buffer(&buffer, at, duration)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn keyed(&mut self) -> bool {
        self.video
            .as_mut()
            .is_some_and(|video| std::mem::take(&mut video.keyed))
    }

    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
        let Some(stream) = self.audio else {
            return Ok(());
        };
        let buffer = buffer(samples.len() * 2, &mut |into| {
            for (to, sample) in into.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
                to.copy_from_slice(&sample.to_le_bytes());
            }
            Ok(())
        })?;
        let duration = samples.len() as i64 / 2 * SECOND / i64::from(SOUND_RATE);
        // SAFETY: a new sample and a live writer.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(duration)?;
            self.writer.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<()> {
        // SAFETY: the writer is alive and writing has begun.
        unsafe { self.writer.Finalize() }.context("The recording file could not be completed")
    }
}
