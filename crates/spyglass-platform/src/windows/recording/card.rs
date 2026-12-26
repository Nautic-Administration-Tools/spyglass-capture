//! A recording whose pictures never leave the graphics card. The video processor cuts, scales and
//! converts each one to NV12, BT.709 in the limited range, and the encoder reads it there.
use super::{
    device::Gpu,
    screen::{with_inset, Capture, Source, Target},
    writer::{kind, pair, Writer},
};
use crate::recording::{Encoder, Film, Inset, Rate};
use anyhow::{bail, Context, Result};
use spyglass_core::Rect;
use std::{mem::ManuallyDrop, path::Path};
use windows::{
    core::Interface,
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_FORMAT_NV12, DXGI_RATIONAL,
            },
        },
        Media::MediaFoundation::*,
    },
};

/// Textures for pictures on their way to the encoder. When all are on the way, the encoder is
/// behind and the next picture is left out.
const TEXTURES: u32 = 8;

/// Where the video goes and what it is like.
#[derive(Clone, Copy, Debug)]
pub struct Shape<'a> {
    pub path: &'a Path,
    /// The size of the video, even, and the part of it that shows the picture.
    pub size: (u32, u32),
    pub shown: (u32, u32),
    pub rate: Rate,
    pub sound: bool,
}

pub struct CardFilm {
    gpu: Gpu,
    source: Box<dyn Source>,
    /// The picture taken last, in BGRA.
    taken: ID3D11Texture2D,
    /// The picture written last, in NV12.
    converted: ID3D11Texture2D,
    video: ID3D11VideoContext,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    output: ID3D11VideoProcessorOutputView,
    samples: IMFVideoSampleAllocatorEx,
    writer: Box<Writer>,
    /// `taken` is newer than `converted`.
    fresh: bool,
    size: (u32, u32),
}

impl CardFilm {
    /// Of a part of one monitor, as `ScreenPictures::of_area`. `fit` gives the shape of the video
    /// for the size of the part.
    pub fn of_area<'a>(
        area: Rect,
        cursor: bool,
        inset: Option<&Inset>,
        fit: impl FnOnce((u32, u32)) -> Shape<'a>,
    ) -> Result<Self> {
        let gpu = Gpu::video()?;
        let capture = Capture::new(gpu.clone(), Target::Area(area), cursor)?;
        let shape = fit(capture.size());
        Self::new(
            gpu.clone(),
            with_inset(gpu, Box::new(capture), inset),
            shape,
        )
    }

    /// The content of one window and nothing else. For tests with a window of their own.
    pub fn of_window(window: isize, width: u32, height: u32, shape: Shape) -> Result<Self> {
        let gpu = Gpu::video()?;
        let target = Target::Window(window, width, height);
        let capture = Capture::new(gpu.clone(), target, false)?;
        Self::new(gpu, Box::new(capture), shape)
    }

    pub(super) fn new(gpu: Gpu, source: Box<dyn Source>, shape: Shape) -> Result<Self> {
        let from = source.size();
        let size = shape.size;
        let render = D3D11_BIND_RENDER_TARGET.0 as u32;
        let taken = gpu.texture(
            from,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_USAGE_DEFAULT,
            render | D3D11_BIND_SHADER_RESOURCE.0 as u32,
            0,
        )?;
        let converted = gpu.texture(size, DXGI_FORMAT_NV12, D3D11_USAGE_DEFAULT, render, 0)?;
        let device: ID3D11VideoDevice = gpu.device.cast()?;
        let video: ID3D11VideoContext = gpu.context.cast()?;
        let rate = DXGI_RATIONAL {
            Numerator: shape.rate.fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        let (mut input, mut output) = (None, None);
        // SAFETY: all descriptions and out pointers are locals, and the textures are alive.
        let processor = unsafe {
            let kinds = device
                .CreateVideoProcessorEnumerator(&content)
                .context("The graphics card cannot convert pictures of this size")?;
            let processor = device.CreateVideoProcessor(&kinds, 0)?;
            let in_view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateVideoProcessorInputView(&taken, &kinds, &in_view, Some(&mut input))?;
            let out_view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateVideoProcessorOutputView(
                &converted,
                &kinds,
                &out_view,
                Some(&mut output),
            )?;
            // No "improvements" of the driver, which would soften or sharpen the text.
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            video.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            let whole = |(width, height): (u32, u32)| RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            video.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&whole(from)));
            video.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&whole(shape.shown)));
            video.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole(size)));
            // Black around a picture that is smaller than the video.
            let black = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 {
                    RGBA: D3D11_VIDEO_COLOR_RGBA {
                        R: 0.0,
                        G: 0.0,
                        B: 0.0,
                        A: 1.0,
                    },
                },
            };
            video.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            let spaces: ID3D11VideoContext1 = video.cast()?;
            spaces.VideoProcessorSetStreamColorSpace1(
                &processor,
                0,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            spaces.VideoProcessorSetOutputColorSpace1(
                &processor,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
            processor
        };
        let (manager, samples) = pool(&gpu, size, shape.rate.fps)?;
        let writer = Writer::on_card(shape.path, size, shape.rate, shape.sound, &manager)?;
        // A software encoder would copy every picture back to memory. The other way is better then.
        if let Some((name, false)) = writer.encoder() {
            bail!("The graphics card has no encoder for this size, only {name}");
        }
        Ok(Self {
            source,
            taken,
            converted,
            video,
            processor,
            input: input.context("No view of the picture")?,
            output: output.context("No view of the video picture")?,
            samples,
            writer: Box::new(writer),
            fresh: false,
            size,
            gpu,
        })
    }

    /// The name of the encoder.
    pub fn encoder(&self) -> String {
        self.writer.encoder().map(|e| e.0).unwrap_or_default()
    }

    fn convert(&mut self) -> Result<()> {
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            // Not an owned reference: it is dropped with `self`.
            pInputSurface: ManuallyDrop::new(Some(self.input.clone())),
            ..Default::default()
        };
        // SAFETY: the processor, views and textures belong to this device and are alive.
        let done = unsafe {
            self.video.VideoProcessorBlt(
                &self.processor,
                &self.output,
                0,
                std::slice::from_ref(&stream),
            )
        };
        // SAFETY: filled just above, and not used again.
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        done.context("The graphics card could not convert a picture")
    }

    /// Hands a copy of `converted` to the encoder, which keeps it as long as it needs it.
    fn submit(&mut self, at: i64, duration: i64) -> Result<bool> {
        self.gpu.check()?;
        // SAFETY: the allocator is set up. The buffer of its samples is a texture of this device.
        unsafe {
            let sample = match self.samples.AllocateSample() {
                Ok(sample) => sample,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(false),
                Err(e) => return Err(e).context("No room for a video picture"),
            };
            let buffer = sample.GetBufferByIndex(0)?;
            let dxgi: IMFDXGIBuffer = buffer.cast()?;
            let mut texture = std::ptr::null_mut();
            dxgi.GetResource(&ID3D11Texture2D::IID, &mut texture)?;
            let texture = ID3D11Texture2D::from_raw(texture);
            self.gpu.context.CopySubresourceRegion(
                &texture,
                dxgi.GetSubresourceIndex()?,
                0,
                0,
                0,
                &self.converted,
                0,
                None,
            );
            let length = buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?;
            buffer.SetCurrentLength(length)?;
            self.writer.put_picture(&sample, at, duration)?;
        }
        Ok(true)
    }
}

/// The device manager that the encoder shares, and the textures it reads.
fn pool(
    gpu: &Gpu,
    size: (u32, u32),
    fps: u32,
) -> Result<(IMFDXGIDeviceManager, IMFVideoSampleAllocatorEx)> {
    // SAFETY: all out pointers are locals.
    unsafe {
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.context("No device manager")?;
        manager.ResetDevice(&gpu.device, token)?;
        let mut samples = std::ptr::null_mut();
        MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut samples)?;
        let samples = IMFVideoSampleAllocatorEx::from_raw(samples);
        samples.SetDirectXManager(&manager)?;
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 2)?;
        let attributes = attributes.context("No settings")?;
        attributes.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
        attributes.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
        let type_ = kind(MFMediaType_Video, MFVideoFormat_NV12, &[])?;
        type_.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0, size.1))?;
        type_.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        type_.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        samples.InitializeSampleAllocatorEx(2, TEXTURES, &attributes, &type_)?;
        Ok((manager, samples))
    }
}

impl Film for CardFilm {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn take(&mut self) -> Result<bool> {
        let new = self.source.copy_newest(&self.taken)?;
        self.fresh |= new;
        Ok(new)
    }

    fn write(&mut self, at: i64, duration: i64) -> Result<bool> {
        if self.fresh {
            self.convert()?;
            self.fresh = false;
        }
        self.submit(at, duration)
    }

    fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
        self.submit(at, duration)
    }

    fn keyed(&mut self) -> bool {
        self.writer.keyed()
    }

    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
        self.writer.sound(samples, at)
    }

    fn finish(self: Box<Self>) -> Result<()> {
        self.writer.finish()
    }
}
