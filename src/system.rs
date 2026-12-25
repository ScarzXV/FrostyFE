//! Volume and battery for the dock menu.
use windows::Win32::Media::Audio::{Endpoints::*, *};
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;

fn with_volume<T>(f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Option<T> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = (|| {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let v: IAudioEndpointVolume = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            f(&v)
        })()
        .ok();
        if init {
            CoUninitialize();
        }
        r
    }
}

pub fn volume() -> Option<(u32, bool)> {
    with_volume(|v| unsafe { Ok(((v.GetMasterVolumeLevelScalar()? * 100.0).round() as u32, v.GetMute()?.as_bool())) })
}
pub fn set_volume(pct: u32) {
    with_volume(|v| unsafe {
        v.SetMasterVolumeLevelScalar(pct.min(100) as f32 / 100.0, std::ptr::null())?;
        v.SetMute(pct == 0, std::ptr::null())
    });
}
pub fn set_mute(m: bool) {
    with_volume(|v| unsafe { v.SetMute(m, std::ptr::null()) });
}

/// Lock, sleep, restart, shut down or sign out.
pub fn power(what: &str) {
    use windows::Win32::System::Shutdown::*;
    unsafe {
        match what {
            "lock" => drop(LockWorkStation()),
            "sleep" => drop(SetSuspendState(false, false, false)),
            // shutdown.exe asks for the needed privilege itself and closes apps politely.
            "restart" => crate::apps::launch(crate::apps::Target::Run("shutdown.exe".into(), "/r /t 0".into())),
            "shutdown" => crate::apps::launch(crate::apps::Target::Run("shutdown.exe".into(), "/s /t 0".into())),
            "signout" => crate::apps::launch(crate::apps::Target::Run("shutdown.exe".into(), "/l".into())),
            _ => {}
        }
    }
}

/// Percent and charging, or None on a desktop PC.
pub fn battery() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    (s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
}
