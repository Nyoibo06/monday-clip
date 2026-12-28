// Captures the sound of one process (and its children) only.
use crate::Res;
use std::sync::mpsc;
use std::time::Duration;
use windows::core::{implement, Interface, Ref};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

#[repr(C)]
struct Blob { vt: u16, reserved: [u16; 3], size: u32, data: *const AUDIOCLIENT_ACTIVATION_PARAMS }

pub fn activate(pid: u32) -> Res<IAudioClient> {
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let blob = Blob { vt: 65, reserved: [0; 3], size: size_of_val(&params) as u32, data: &params }; // VT_BLOB
    let (tx, rx) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
    unsafe {
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID,
            Some(&blob as *const Blob as *const PROPVARIANT), &handler)?;
        rx.recv_timeout(Duration::from_secs(3))?;
        let (mut result, mut unknown) = (Default::default(), None);
        op.GetActivateResult(&mut result, &mut unknown)?;
        result.ok()?;
        Ok(unknown.ok_or("no audio client")?.cast()?)
    }
}
