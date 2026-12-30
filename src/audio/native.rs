use super::{Device, Error, Kind};
use windows::{
    core::PWSTR,
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::RPC_E_CHANGED_MODE,
        Media::Audio::{
            eCapture, eMultimedia, eRender, EDataFlow, Endpoints::IAudioEndpointVolume, IMMDevice,
            IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
            STGM_READ,
        },
    },
};

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self, Error> {
        // 兼容已经使用 STA 的线程，每次成功初始化都在原线程释放。
        let mut hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        }
        hr.ok().map_err(|_| Error::Unavailable)?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator, Error> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }
        .map_err(|_| Error::Unavailable)
}

// GetId 和 PropVariantToStringAlloc 均返回调用方负责释放的 COM 字符串。
unsafe fn take_string(value: PWSTR) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let result = unsafe { value.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    result
}

fn name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let properties = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = properties.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value);
        let _ = PropVariantClear(&mut value);
        take_string(text.ok()?)
    }
}

fn active(
    manager: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Result<impl Iterator<Item = (String, IMMDevice)>, Error> {
    let devices = unsafe { manager.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
        .map_err(|_| Error::Unavailable)?;
    let count = unsafe { devices.GetCount() }.map_err(|_| Error::Unavailable)?;
    // 枚举期间已移除的端点不影响其余设备。
    Ok((0..count).filter_map(move |i| unsafe {
        let device = devices.Item(i).ok()?;
        let id = take_string(device.GetId().ok()?)?;
        Some((id, device))
    }))
}

/// 枚举活动的输出和输入端点，保留不支持读取音量或静音的设备。
pub fn devices() -> Result<Vec<Device>, Error> {
    let _apartment = Apartment::enter()?;
    let manager = enumerator()?;
    let mut result = Vec::new();
    for (kind, flow) in [(Kind::Output, eRender), (Kind::Input, eCapture)] {
        let default_id = unsafe {
            manager
                .GetDefaultAudioEndpoint(flow, eMultimedia)
                .and_then(|d| d.GetId())
                .ok()
                .and_then(|id| take_string(id))
        };
        for (id, device) in active(&manager, flow)? {
            let control = unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok();
            let volume = control.as_ref().and_then(|c| unsafe {
                c.GetMasterVolumeLevelScalar()
                    .ok()
                    .map(|level| (level * 100.0).round() as u8)
            });
            let muted = control
                .as_ref()
                .and_then(|c| unsafe { c.GetMute().ok().map(|value| value.as_bool()) });
            result.push(Device {
                default: default_id.as_ref() == Some(&id),
                id,
                kind,
                name: name(&device).unwrap_or_default(),
                volume,
                muted,
            });
        }
    }
    Ok(result)
}

fn change_output(
    id: &str,
    change: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<()>,
) -> Result<(), Error> {
    let _apartment = Apartment::enter()?;
    let manager = enumerator()?;
    // 只从当前活动输出中精确匹配，不把输入或已断开的设备替换为默认设备。
    let (_, device) = active(&manager, eRender)?
        .find(|(key, _)| key == id)
        .ok_or(Error::DeviceUnavailable)?;
    let control =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|_| Error::DeviceUnavailable)?;
    change(&control).map_err(|_| Error::WriteFailed)
}

/// 调整指定输出设备的系统主音量，范围为 0 到 100。不会自动取消静音。
pub fn set_volume(id: &str, volume: u8) -> Result<(), Error> {
    if volume > 100 {
        return Err(Error::InvalidVolume);
    }
    change_output(id, |control| unsafe {
        control.SetMasterVolumeLevelScalar(f32::from(volume) / 100.0, std::ptr::null())
    })
}

/// 设置指定输出设备的系统静音状态，影响该端点上的所有应用。
pub fn set_mute(id: &str, muted: bool) -> Result<(), Error> {
    change_output(id, |control| unsafe {
        control.SetMute(muted, std::ptr::null())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_percent_is_rejected_before_accessing_a_device() {
        assert_eq!(set_volume("", 101), Err(Error::InvalidVolume));
    }

    #[test]
    #[ignore = "读取实际音频端点，要求 Windows 音频服务可用"]
    fn hardware_snapshot() {
        let devices = devices().unwrap();
        let mut ids = std::collections::HashSet::new();
        for device in &devices {
            assert!(!device.id.is_empty() && ids.insert(&device.id));
            assert!(device.volume.is_none_or(|value| value <= 100));
        }
        for kind in [Kind::Output, Kind::Input] {
            let defaults = devices
                .iter()
                .filter(|d| d.kind == kind && d.default)
                .count();
            assert!(defaults <= 1);
        }
        for id in devices
            .iter()
            .filter(|d| d.kind == Kind::Input)
            .map(|d| d.id.as_str())
            .chain(["missing-endpoint"])
        {
            assert_eq!(
                change_output(id, |_| panic!("unexpected writable output")),
                Err(Error::DeviceUnavailable)
            );
        }
    }
}
