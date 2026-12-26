//! The H.264 stream of a recording and the settings of its encoder.
use super::writer::{kind, pair};
use crate::recording::{Rate, SECOND};
use anyhow::{Context, Result};
use spyglass_core::video::VideoQuality;
use windows::{
    core::{Interface, GUID, PWSTR},
    Win32::{
        Media::MediaFoundation::{
            eAVEncCommonRateControlMode_Quality, eAVEncH264VProfile_High,
            CODECAPI_AVEncCommonQuality, CODECAPI_AVEncCommonQualityVsSpeed,
            CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
            CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncNumWorkerThreads,
            CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFAttributes,
            IMFMediaType, IMFSinkWriter, IMFSinkWriterEx, IMFTransform, MFCreateAttributes,
            MFMediaType_Video, MFNominalRange_16_235, MFT_ENUM_HARDWARE_URL_Attribute,
            MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, MFT_FRIENDLY_NAME_Attribute, MFVideoFormat_H264,
            MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFVideoPrimaries_BT709,
            MFVideoTransFunc_709, MFVideoTransferMatrix_BT709, MF_MT_AVG_BITRATE,
            MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
            MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_TRANSFER_FUNCTION,
            MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
        },
        System::Variant::VARIANT,
    },
};

/// The longest time without a key frame, so players can seek. The file is also complete only up
/// to the last one, so this is what a crash can cost.
const KEY_EVERY: i64 = 2 * SECOND;
/// Of 100, for the rate control that keeps the quality the same.
fn steady(quality: VideoQuality) -> u32 {
    match quality {
        VideoQuality::Small => 70,
        VideoQuality::Normal => 90,
        VideoQuality::High => 97,
    }
}

pub(super) struct Video {
    pub stream: u32,
    pub size: (u32, u32),
    codec: Option<ICodecAPI>,
    last_key: i64,
    /// A key frame was asked for since someone looked.
    pub keyed: bool,
}

impl Video {
    /// The encoder counts pictures, but unchanged ones are rare. So key frames go by time.
    pub fn before(&mut self, at: i64) -> Result<()> {
        if at - self.last_key >= KEY_EVERY {
            if let Some(codec) = &self.codec {
                // SAFETY: a live encoder and local values. One that refuses keeps its own way.
                let _ = unsafe {
                    codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32))
                };
            }
            self.last_key = at;
            self.keyed = true;
        }
        Ok(())
    }
}

/// # Safety
/// `writer` must be alive and not yet writing.
pub(super) unsafe fn add_video(
    writer: &IMFSinkWriter,
    (width, height): (u32, u32),
    Rate { fps, quality }: Rate,
    card: bool,
) -> Result<Video> {
    let rate = (u64::from(width) * u64::from(height) * u64::from(fps) / 10)
        .clamp(1_500_000, 20_000_000) as u32;
    let rate = match quality {
        VideoQuality::Small => rate / 2,
        VideoQuality::Normal => rate,
        VideoQuality::High => rate * 2,
    };
    let numbers = [(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)];
    let out = kind(MFMediaType_Video, MFVideoFormat_H264, &numbers)?;
    out.SetUINT32(&MF_MT_AVG_BITRATE, rate)?;
    out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
    mark_colours(&out)?;
    let input = kind(MFMediaType_Video, MFVideoFormat_NV12, &numbers)?;
    mark_colours(&input)?;
    if !card {
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
    }
    for type_ in [&out, &input] {
        type_.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        type_.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        type_.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    }
    let stream = writer.AddStream(&out)?;
    // Encoders differ in what they accept. Their own settings are the fallback.
    // Pictures from memory may go to the encoder of Windows, also when the graphics card was asked:
    // it does not take every size.
    let settings = settings(fps, quality, card)?;
    writer
        .SetInputMediaType(stream, &input, &settings)
        .or_else(|_| writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>))
        .context("This computer has no H.264 encoder for this size")?;
    let mut codec = std::ptr::null_mut();
    let found = writer.GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, &mut codec);
    // SAFETY: on success the pointer is an `ICodecAPI` that we own.
    let codec = found.ok().map(|()| ICodecAPI::from_raw(codec));
    Ok(Video {
        stream,
        size: (width, height),
        codec,
        last_key: 0,
        keyed: false,
    })
}

/// Says what the numbers in the video mean, so every player shows the same colours.
unsafe fn mark_colours(type_: &IMFMediaType) -> Result<()> {
    type_.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    type_.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    type_.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    type_.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(())
}

/// Sharp text with little to do: the same quality for every picture, so still ones cost almost
/// nothing and moving ones stay readable. No pictures that depend on later ones.
unsafe fn settings(fps: u32, quality: VideoQuality, card: bool) -> Result<IMFAttributes> {
    let mut made: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut made, 7)?;
    let made = made.context("Media Foundation gave no settings")?;
    let mode = eAVEncCommonRateControlMode_Quality.0 as u32;
    for (key, value) in [
        (CODECAPI_AVEncCommonRateControlMode, mode),
        (CODECAPI_AVEncCommonQuality, steady(quality)),
        // Longer than `KEY_EVERY`, which decides.
        (CODECAPI_AVEncMPVGOPSize, fps * 20),
        (CODECAPI_AVEncMPVDefaultBPictureCount, 0),
    ] {
        made.SetUINT32(&key, value)?;
    }
    if !card {
        // The encoder of Windows would otherwise hold back some 90 pictures, hundreds of
        // megabytes, and use the processor for much more than is needed.
        made.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
        made.SetUINT32(&CODECAPI_AVEncCommonQualityVsSpeed, 33)?;
        made.SetUINT32(&CODECAPI_AVEncNumWorkerThreads, 2)?;
    }
    Ok(made)
}

/// The name of the encoder of `stream`, and whether it is one of the graphics card.
pub(super) fn encoder(writer: &IMFSinkWriter, stream: u32) -> Option<(String, bool)> {
    let writer: IMFSinkWriterEx = writer.cast().ok()?;
    // The sink writer may put converters before the encoder. The encoder comes last.
    let mut found = None;
    for index in 0.. {
        let mut category = GUID::zeroed();
        let mut transform: Option<IMFTransform> = None;
        // SAFETY: the out pointers are locals.
        if unsafe {
            writer.GetTransformForStream(stream, index, Some(&mut category), &mut transform)
        }
        .is_err()
        {
            break;
        }
        found = transform;
    }
    // SAFETY: a live transform.
    let attributes = unsafe { found?.GetAttributes() }.ok()?;
    let text = |key: &GUID| {
        let (mut words, mut length) = (PWSTR::null(), 0);
        // SAFETY: the out pointers are locals. The text is freed after it is copied.
        unsafe {
            attributes
                .GetAllocatedString(key, &mut words, &mut length)
                .ok()?;
            let copy = words.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(words.0.cast()));
            copy
        }
    };
    // Hardware encoders often give no name, only who made them.
    let name = text(&MFT_FRIENDLY_NAME_Attribute)
        .or_else(|| text(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute))
        .unwrap_or_default();
    Some((name, text(&MFT_ENUM_HARDWARE_URL_Attribute).is_some()))
}
