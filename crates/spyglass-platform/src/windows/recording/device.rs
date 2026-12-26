//! The one Direct3D device that capture, conversion and encoder share.
use anyhow::{bail, Result};
use windows::{
    core::Interface,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
                ID3D11Texture2D, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE, D3D11_USAGE_DEFAULT,
            },
            Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
    },
};

#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl Gpu {
    /// For copies to memory. WARP keeps it working in a virtual machine without a graphics card.
    pub fn any() -> Result<Self> {
        make(
            &[D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP],
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        )
    }

    /// For conversion and encoding on the graphics card.
    pub fn video() -> Result<Self> {
        make(
            &[D3D_DRIVER_TYPE_HARDWARE],
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        )
    }

    pub fn texture(
        &self,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        usage: D3D11_USAGE,
        bind: u32,
        access: u32,
    ) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: usage,
            BindFlags: bind,
            CPUAccessFlags: access,
            ..Default::default()
        };
        let mut made = None;
        // SAFETY: the description and the out pointer are locals.
        unsafe {
            self.device
                .CreateTexture2D(&description, None, Some(&mut made))
        }?;
        made.ok_or_else(|| anyhow::anyhow!("No room for the pictures"))
    }

    /// BGRA pixels on the graphics card, to fill from memory and to copy from.
    pub fn plain(&self, size: (u32, u32)) -> Result<ID3D11Texture2D> {
        let shown = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        self.texture(
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_USAGE_DEFAULT,
            shown,
            0,
        )
    }

    /// Fails after the graphics card was reset or taken away, when copies silently do nothing.
    pub fn check(&self) -> Result<()> {
        // SAFETY: the device is alive.
        unsafe { self.device.GetDeviceRemovedReason() }
            .map_err(|e| anyhow::anyhow!("The graphics card was reset: {e}"))
    }
}

fn make(drivers: &[D3D_DRIVER_TYPE], flags: D3D11_CREATE_DEVICE_FLAG) -> Result<Gpu> {
    let mut last = None;
    for &driver in drivers {
        let (mut device, mut context) = (None, None);
        // SAFETY: the out pointers are locals that live through the call.
        let made = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match (made, device, context) {
            (Ok(()), Some(device), Some(context)) => {
                // Capture and Media Foundation use it from threads of their own.
                // SAFETY: every Direct3D 11 device has this interface.
                unsafe {
                    let _ = device
                        .cast::<ID3D11Multithread>()?
                        .SetMultithreadProtected(true);
                }
                return Ok(Gpu { device, context });
            }
            (made, ..) => last = made.err(),
        }
    }
    bail!("The graphics system could not be started: {last:?}")
}
