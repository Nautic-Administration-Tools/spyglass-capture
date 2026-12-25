//! The sound devices and the programs of this computer.
use super::{loopback, programs, sound::Stream};
use crate::recording::{Device, Flow, Program, Session, Sound, SoundSystem, Watch};
use anyhow::{Context, Result};
use windows::{
    core::{Interface, PWSTR},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{
            eCapture, eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
            DEVICE_STATE_ACTIVE,
        },
        System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ},
    },
};

pub struct SystemSound {
    devices: IMMDeviceEnumerator,
}

impl SystemSound {
    /// Call `prepare_recording` first, on the same thread.
    pub fn new() -> Result<Self> {
        // SAFETY: COM is initialised.
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .context("Windows gave no list of sound devices")?;
        Ok(Self { devices })
    }

    fn endpoints(&self, flow: Flow) -> Result<Vec<IMMDevice>> {
        // SAFETY: the enumerator is alive, and the index is below the count.
        unsafe {
            let all = self
                .devices
                .EnumAudioEndpoints(data_flow(flow), DEVICE_STATE_ACTIVE)?;
            Ok((0..all.GetCount()?)
                .filter_map(|i| all.Item(i).ok())
                .collect())
        }
    }
}

fn data_flow(flow: Flow) -> windows::Win32::Media::Audio::EDataFlow {
    match flow {
        Flow::Speakers => eRender,
        Flow::Microphone => eCapture,
    }
}

/// # Safety
/// `text` must be a string that Windows allocated for the caller.
unsafe fn take(text: PWSTR) -> String {
    let owned = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0.cast_const().cast()));
    owned
}

fn id_of(device: &IMMDevice) -> Result<String> {
    // SAFETY: the returned string is ours to free.
    Ok(unsafe { take(device.GetId()?) })
}

fn name_of(device: &IMMDevice) -> Result<String> {
    // SAFETY: the property store and value live through the calls.
    unsafe {
        let value = device
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_Device_FriendlyName)?;
        Ok(value.to_string())
    }
}

impl SoundSystem for SystemSound {
    fn default_device(&self, flow: Flow) -> Option<String> {
        // SAFETY: the enumerator is alive.
        let device = unsafe {
            self.devices
                .GetDefaultAudioEndpoint(data_flow(flow), eConsole)
        };
        id_of(&device.ok()?).ok()
    }

    fn devices(&self, flow: Flow) -> Result<Vec<Device>> {
        Ok(self
            .endpoints(flow)?
            .iter()
            .filter_map(|d| {
                Some(Device {
                    id: id_of(d).ok()?,
                    name: name_of(d).unwrap_or_else(|_| "Sound device".into()),
                })
            })
            .collect())
    }

    fn open_device(&self, flow: Flow, id: &str) -> Result<Box<dyn Sound>> {
        Ok(Box::new(Stream::device(&self.devices, flow, id)?))
    }

    fn open_program(&self, process: u32) -> Result<Box<dyn Sound>> {
        Ok(Box::new(loopback::open(process)?))
    }

    fn watch(&self, process: u32) -> Option<Box<dyn Watch>> {
        Some(Box::new(programs::Running::of(process)?))
    }

    fn programs(&self) -> Result<Vec<Program>> {
        programs::running()
    }

    fn sessions(&self) -> Result<Vec<Session>> {
        let mut found = Vec::new();
        for device in self.endpoints(Flow::Speakers)? {
            // SAFETY: the objects are alive, and the index is below the count. A device or session
            // that goes away gives an error and is skipped.
            unsafe {
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(all) = manager.GetSessionEnumerator() else {
                    continue;
                };
                for i in 0..all.GetCount().unwrap_or(0) {
                    let Ok(control) = all.GetSession(i) else {
                        continue;
                    };
                    let Ok(session) = control.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    // S_OK means it is the session of the system sounds.
                    if session.IsSystemSoundsSession().0 == 0 {
                        continue;
                    }
                    let Ok(process) = session.GetProcessId() else {
                        continue;
                    };
                    let active = control
                        .GetState()
                        .is_ok_and(|s| s == AudioSessionStateActive);
                    found.push(Session { process, active });
                }
            }
        }
        Ok(found)
    }

    fn windowed(&self) -> Result<Vec<u32>> {
        programs::windowed()
    }

    fn title(&self, process: u32) -> Option<String> {
        programs::description(process)
    }
}
