//! Webcams through Media Foundation. A thread reads the pictures, so a slow camera never holds up
//! the recording.
use super::writer::kind;
use crate::recording::Feed;
use anyhow::{bail, Context, Result};
use spyglass_core::video::Camera;
use std::time::{Duration, Instant};
use windows::{
    core::{GUID, PWSTR},
    Win32::{
        Foundation::E_ACCESSDENIED,
        Media::MediaFoundation::{
            IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader,
            MFCreateAttributes, MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources,
            MFMediaType_Video, MFVideoFormat_RGB32, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
            MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS,
            MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
        },
        System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED},
    },
};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// The box in the video is small, so more than this only costs time.
const ENOUGH: (u32, u32) = (1280, 720);
/// Most cameras give their first picture within two seconds.
const FIRST_PICTURE: Duration = Duration::from_secs(3);

/// Every webcam with the thing that opens it. Opens none.
fn found() -> Result<Vec<(Camera, IMFActivate)>> {
    // SAFETY: the out pointers are locals. The list and its items are ours, and each item is taken
    // out once before the list is freed.
    unsafe {
        let mut wanted: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut wanted, 1)?;
        let wanted = wanted.context("Media Foundation gave no settings")?;
        wanted.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let (mut list, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
        MFEnumDeviceSources(&wanted, &mut list, &mut count)
            .context("Windows could not list the webcams")?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let items: Vec<_> = (0..count as usize)
            .filter_map(|i| list.add(i).read())
            .collect();
        CoTaskMemFree(Some(list.cast()));
        let camera = |item: IMFActivate| {
            let id = text(
                &item,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )?;
            let name = text(&item, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME);
            let name = name.unwrap_or_else(|| "Webcam".into());
            Some((Camera { id, name }, item))
        };
        Ok(items.into_iter().filter_map(camera).collect())
    }
}

fn text(item: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut words, mut length) = (PWSTR::null(), 0);
    // SAFETY: the out pointers are locals. The text is freed after it is copied.
    unsafe {
        item.GetAllocatedString(key, &mut words, &mut length).ok()?;
        let copy = words.to_string().ok();
        CoTaskMemFree(Some(words.0.cast()));
        copy
    }
}

/// The webcams that are plugged in. Opens none. `prepare_recording` comes first.
pub fn cameras() -> Result<Vec<Camera>> {
    Ok(found()?.into_iter().map(|(camera, _)| camera).collect())
}

/// Turns the webcam with this id on, or the first one. It goes off when nobody holds the feed any
/// more. Returns after its first picture, or when that takes too long. Trouble is in the feed.
pub fn open_camera(id: Option<String>) -> Feed {
    let feed = Feed::default();
    let mine = feed.clone();
    let started = std::thread::Builder::new()
        .name("webcam".into())
        .spawn(move || {
            if let Err(e) = run(id.as_deref(), &mine) {
                eprintln!("The webcam ended: {e:#}");
                mine.fail(said(&e));
            }
        });
    if started.is_err() {
        feed.fail("The webcam could not be started".into());
    }
    let asked = Instant::now();
    while !feed.has_begun() && asked.elapsed() < FIRST_PICTURE {
        std::thread::sleep(Duration::from_millis(10));
    }
    feed
}

/// What the user reads.
fn said(e: &anyhow::Error) -> String {
    let code = e.downcast_ref::<windows::core::Error>().map(|e| e.code());
    let text = match code {
        Some(E_ACCESSDENIED) => {
            "Windows does not let Spyglass use the webcam. Allow it in the Windows settings, under privacy and camera"
        }
        Some(MF_E_HW_MFT_FAILED_START_STREAMING | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED) => {
            "Another program uses the webcam"
        }
        Some(_) => "The webcam stopped working",
        None => return format!("{e:#}"),
    };
    text.into()
}

/// Turns the camera off, also after trouble.
struct Opened(IMFMediaSource);
impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: a live source. Nothing uses it afterwards.
        let _ = unsafe { self.0.Shutdown() };
    }
}

fn run(id: Option<&str>, feed: &Feed) -> Result<()> {
    // SAFETY: once on this new thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let mut all = found()?;
    let at = match id {
        Some(id) => all.iter().position(|(camera, _)| camera.id == id),
        None => (!all.is_empty()).then_some(0),
    };
    let Some(at) = at else {
        bail!(match all.is_empty() {
            true => "No webcam was found",
            false => "The chosen webcam is not connected",
        });
    };
    let (_, item) = all.swap_remove(at);
    // SAFETY: live objects and local out pointers throughout.
    unsafe {
        let source = Opened(item.ActivateObject::<IMFMediaSource>()?);
        let mut settings: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut settings, 1)?;
        let settings = settings.context("Media Foundation gave no settings")?;
        // Turns what the camera sends, often MJPEG or YUY2, into plain pixels.
        settings.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source.0, &settings)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        if let Some(native) = best(&reader) {
            // One that is refused leaves the choice of the camera itself.
            let _ = reader.SetCurrentMediaType(VIDEO, None, &native);
        }
        let plain = kind(MFMediaType_Video, MFVideoFormat_RGB32, &[])?;
        reader.SetCurrentMediaType(VIDEO, None, &plain)?;
        let mut shape = shape(&reader)?;
        while !feed.is_alone() {
            let (mut flags, mut sample) = (0u32, None::<IMFSample>);
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                bail!("The webcam was disconnected");
            }
            if let Some(sample) = sample {
                if flags != 0 {
                    shape = self::shape(&reader)?;
                }
                show(&sample, shape, feed)?;
            }
        }
    }
    Ok(())
}

/// Width, height and bytes from one row to the next. Below zero the lowest row comes first.
type Shape = (u32, u32, i32);

unsafe fn shape(reader: &IMFSourceReader) -> Result<Shape> {
    let now = reader.GetCurrentMediaType(VIDEO)?;
    let (width, height) = halves(now.GetUINT64(&MF_MT_FRAME_SIZE)?);
    let stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE);
    let stride = stride.map_or(width as i32 * 4, |stride| stride as i32);
    if width == 0 || height == 0 || stride.unsigned_abs() < width * 4 {
        bail!("The webcam gives pictures that Spyglass cannot read");
    }
    Ok((width, height, stride))
}

unsafe fn show(sample: &IMFSample, (width, height, stride): Shape, feed: &Feed) -> Result<()> {
    let buffer = sample.ConvertToContiguousBuffer()?;
    let (mut data, mut length) = (std::ptr::null_mut(), 0);
    buffer.Lock(&mut data, None, Some(&mut length))?;
    let from = std::slice::from_raw_parts(data, length as usize);
    let (row, step) = (width as usize * 4, stride.unsigned_abs() as usize);
    // A short sample is left out.
    if from.len() >= step * (height as usize - 1) + row {
        feed.put((width, height), |into| {
            for (y, into) in into.chunks_exact_mut(row).enumerate() {
                let y = if stride < 0 {
                    height as usize - 1 - y
                } else {
                    y
                };
                into.copy_from_slice(&from[y * step..y * step + row]);
            }
        });
    }
    buffer.Unlock()?;
    Ok(())
}

fn halves(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

/// The kind of picture of this camera that suits a small box best: smooth first, then near
/// `ENOUGH`.
unsafe fn best(reader: &IMFSourceReader) -> Option<IMFMediaType> {
    let mut all = Vec::new();
    while let Ok(native) = reader.GetNativeMediaType(VIDEO, all.len() as u32) {
        let number = |key: &GUID| native.GetUINT64(key).map_or((0, 1), halves);
        let (size, rate) = (number(&MF_MT_FRAME_SIZE), number(&MF_MT_FRAME_RATE));
        all.push((suits(size, rate.0 / rate.1.max(1)), native));
    }
    let best = all.into_iter().min_by_key(|(cost, _)| *cost)?;
    Some(best.1)
}

/// Lower is better.
fn suits(size: (u32, u32), rate: u32) -> (bool, u64) {
    let pixels = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    (rate < 24, pixels(size).abs_diff(pixels(ENOUGH)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smooth_picture_of_a_useful_size_is_chosen() {
        let offers = [
            ((1920, 1080), 30),
            ((1280, 720), 10),
            ((1280, 720), 30),
            ((640, 480), 30),
        ];
        let best = offers.iter().min_by_key(|(s, r)| suits(*s, *r)).unwrap();
        assert_eq!(*best, ((1280, 720), 30));
        assert_eq!(halves(super::super::writer::pair(1280, 720)), (1280, 720));
    }

    /// Opens no camera.
    #[test]
    fn the_webcams_can_be_listed() {
        super::super::prepare_recording().unwrap();
        for camera in cameras().unwrap() {
            assert!(!camera.id.is_empty() && !camera.name.is_empty());
        }
    }

    #[test]
    fn a_webcam_that_is_away_is_told() {
        super::super::prepare_recording().unwrap();
        let feed = open_camera(Some("not a webcam".into()));
        let why = feed.trouble().unwrap();
        assert!(why.contains("webcam"), "{why}");
    }
}
