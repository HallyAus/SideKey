//! On-demand mute state of the Windows default capture endpoint. A call app
//! can choose a different microphone or maintain its own software mute state.
use windows::Win32::{
    Media::Audio::{
        eCapture, eConsole, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
};

/// One snapshot, with no audio stream, notifications or endpoint changes.
/// An unavailable endpoint or a failed query leaves the indicator unknown.
pub fn is_muted() -> Option<bool> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: matches one successful initialization on this worker.
            // COM interface guards were created later and are released first.
            unsafe { CoUninitialize() }
        }
    }

    // SAFETY: all interfaces stay on this thread. A conflicting apartment
    // exits before constructing the guard. Both S_OK and S_FALSE need it.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return None;
        }
        let _apartment = Apartment;
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let endpoint = devices.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
        let volume: IAudioEndpointVolume = endpoint.Activate(CLSCTX_ALL, None).ok()?;
        Some(volume.GetMute().ok()?.as_bool())
    }
}
