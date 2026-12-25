//! Reads a video file back with the reader of Media Foundation. The tests use it to see what a
//! player would see.
use crate::recording::Probe;
use anyhow::{Context, Result};
use std::path::Path;
use windows::{
    core::HSTRING,
    Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MFAudioFormat_PCM,
        MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio,
        MFMediaType_Video, MFVideoFormat_RGB32, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READERF_ENDOFSTREAM,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    },
};

pub fn probe(path: &Path) -> Result<Probe> {
    // SAFETY: all pointers are to locals that live through each call.
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.context("No settings")?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attributes)
            .context("The video cannot be read")?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        // A file that was never completed does not say how long it is.
        let duration = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()
            .and_then(|d| u64::try_from(&d).ok());
        let mut probe = Probe {
            ms: duration.unwrap_or(0) / 10_000,
            ..Probe::default()
        };
        if let Ok(native) = reader.GetNativeMediaType(video, 0) {
            let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
            (probe.width, probe.height) = ((size >> 32) as u32, size as u32);
            let rgb: IMFMediaType = MFCreateMediaType()?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(video, None, &rgb)?;
            let now = reader.GetCurrentMediaType(video)?;
            let shown = now.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((shown >> 32) as usize, shown as u32 as usize);
            let stride = now
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or(width as i32 * 4, |s| s as i32);
            while let Some((at, sample)) = next(&reader, video)? {
                let bytes = bytes(&sample)?;
                // The centre of the picture that was encoded, not of the padding of the decoder.
                let (x, y) = (probe.width as usize / 2, probe.height as usize / 2);
                let row = if stride < 0 { height - 1 - y } else { y };
                let i = row * stride.unsigned_abs() as usize + x * 4;
                let p = bytes.get(i..i + 3).context("A picture is too small")?;
                probe
                    .pictures
                    .push((at as u64 / 10_000, [p[2], p[1], p[0]]));
            }
        }

        if reader.GetNativeMediaType(audio, 0).is_ok() {
            let pcm: IMFMediaType = MFCreateMediaType()?;
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            reader.SetCurrentMediaType(audio, None, &pcm)?;
            while let Some((_, sample)) = next(&reader, audio)? {
                let bytes = bytes(&sample)?;
                probe.sound_frames += bytes.len() as u64 / 4;
                let loudest = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b).unsigned_abs())
                    .max();
                probe.loudest = probe.loudest.max(loudest.unwrap_or(0));
            }
        }
        Ok(probe)
    }
}

/// # Safety
/// `reader` must be alive.
unsafe fn next(reader: &IMFSourceReader, stream: u32) -> Result<Option<(i64, IMFSample)>> {
    loop {
        let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
        reader.ReadSample(
            stream,
            0,
            None,
            Some(&mut flags),
            Some(&mut time),
            Some(&mut sample),
        )?;
        if let Some(sample) = sample {
            return Ok(Some((time, sample)));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
    }
}

/// # Safety
/// `sample` must be alive.
unsafe fn bytes(sample: &IMFSample) -> Result<Vec<u8>> {
    let buffer = sample.ConvertToContiguousBuffer()?;
    let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
    buffer.Lock(&mut data, None, Some(&mut length))?;
    let copy = std::slice::from_raw_parts(data, length as usize).to_vec();
    buffer.Unlock()?;
    Ok(copy)
}
