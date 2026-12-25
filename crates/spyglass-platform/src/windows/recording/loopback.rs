//! What one process and the processes it started play (process loopback, Windows 10 2004 and
//! later). After Microsoft's ApplicationLoopback sample: the format is chosen by us, because this
//! kind of client has no `GetMixFormat`, and the stream wants an event handle.
use super::sound::{Stream, CONVERT, FORMAT};
use crate::recording::SECOND;
use anyhow::{bail, Context, Result};
use std::{mem::ManuallyDrop, sync::mpsc, time::Duration};
use windows::{
    core::{IUnknown, Interface, Ref, HRESULT, PCWSTR},
    Win32::{
        Media::Audio::{
            ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioClient, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        },
        System::{
            Com::{StructuredStorage::PROPVARIANT, BLOB},
            Threading::CreateEventW,
            Variant::VT_BLOB,
        },
    },
};
use windows_core::implement;

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

pub(super) fn open(process: u32) -> Result<Stream> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // Never dropped: it would free the blob, which is a local.
    let mut value = ManuallyDrop::new(PROPVARIANT::default());
    let (send, done) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(send).into();
    // SAFETY: a blob that points at `params`, which outlives the activation that is waited for.
    unsafe {
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: (&raw mut params).cast(),
        };
        let operation = ActivateAudioInterfaceAsync::<PCWSTR, _>(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*value),
            &handler,
        )?;
        if done.recv_timeout(Duration::from_secs(3)).is_err() {
            // `params` was read when the activation was asked, so returning is safe.
            bail!("Windows did not open the sound of the app");
        }
        let (mut result, mut client) = (HRESULT(0), None::<IUnknown>);
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        let client: IAudioClient = client.context("Windows gave no sound of the app")?.cast()?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | CONVERT,
            SECOND,
            0,
            &FORMAT,
            None,
        )?;
        // The sound is taken by asking, but this kind of stream does not start without an event.
        let event = CreateEventW(None, false, false, None)?;
        if let Err(e) = client.SetEventHandle(event) {
            let _ = windows::Win32::Foundation::CloseHandle(event);
            return Err(e.into());
        }
        Stream::start(client, Some(event))
    }
}
