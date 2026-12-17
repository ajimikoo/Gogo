//! Device bridge: WASAPI output volume/mute, battery, brightness (worker thread).

use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use windows::core::{implement_decl, IUnknown, GUID, PCWSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{POINT, PROPERTYKEY};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, AUDIO_VOLUME_NOTIFICATION_DATA,
    DEVICE_STATE,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Variant::VT_LPWSTR;

use crate::core::model::DeviceStatus;

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const PKEY_DEVICE_FRIENDLY_NAME_FMTID: GUID =
    GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
const PKEY_DEVICE_FRIENDLY_NAME_PID: u32 = 14;

const REBIND_FALLBACK_WITH_NOTIFY: Duration = Duration::from_secs(60);
const REBIND_FALLBACK_NO_NOTIFY: Duration = Duration::from_secs(5);
const POWER_FALLBACK_WITH_BRIGHTNESS: Duration = Duration::from_secs(10);
const POWER_FALLBACK_POWER_ONLY: Duration = Duration::from_secs(30);

struct Commands {
    stopping: bool,
    req_rebind: bool,
    req_volume_refresh: bool,
    req_power: bool,
    req_volume_pct: Option<i32>,
    req_mute_toggles: u32,
}

struct Shared {
    status: Mutex<DeviceStatus>,
    cmd: Mutex<Commands>,
    cmd_cv: Condvar,
    on_update: Box<dyn Fn() + Send + Sync>,
    worker_tid: Mutex<Option<ThreadId>>,
}

impl Shared {
    fn signal(&self) {
        self.cmd_cv.notify_one();
    }

    fn publish_if_changed(&self, local: &mut DeviceStatus, candidate: DeviceStatus) {
        if *local == candidate {
            return;
        }
        *local = candidate;
        {
            let mut guard = self.status.lock().unwrap();
            *guard = local.clone();
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.on_update)()));
    }
}

pub struct DeviceBridge {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl DeviceBridge {
    pub fn new<F: Fn() + Send + Sync + 'static>(on_update: F) -> Self {
        let shared = Arc::new(Shared {
            status: Mutex::new(DeviceStatus::default()),
            cmd: Mutex::new(Commands {
                stopping: false,
                req_rebind: true,
                req_volume_refresh: false,
                req_power: true,
                req_volume_pct: None,
                req_mute_toggles: 0,
            }),
            cmd_cv: Condvar::new(),
            on_update: Box::new(on_update),
            worker_tid: Mutex::new(None),
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("gogoisland-device".into())
            .spawn(move || worker_loop(worker_shared))
            .ok();
        Self {
            shared,
            worker: Mutex::new(handle),
        }
    }

    pub fn snapshot(&self) -> DeviceStatus {
        self.shared.status.lock().unwrap().clone()
    }

    pub fn refresh_power_and_brightness(&self) {
        let mut cmd = self.shared.cmd.lock().unwrap();
        if cmd.stopping {
            return;
        }
        cmd.req_power = true;
        drop(cmd);
        self.shared.signal();
    }

    pub fn refresh_audio_endpoint(&self) {
        let mut cmd = self.shared.cmd.lock().unwrap();
        if cmd.stopping {
            return;
        }
        cmd.req_rebind = true;
        drop(cmd);
        self.shared.signal();
    }

    pub fn toggle_mute(&self) {
        let mut cmd = self.shared.cmd.lock().unwrap();
        if cmd.stopping {
            return;
        }
        cmd.req_mute_toggles = cmd.req_mute_toggles.saturating_add(1);
        drop(cmd);
        self.shared.signal();
    }

    pub fn set_volume_pct(&self, pct: i32) {
        let mut cmd = self.shared.cmd.lock().unwrap();
        if cmd.stopping {
            return;
        }
        cmd.req_volume_pct = Some(pct.clamp(0, 100));
        drop(cmd);
        self.shared.signal();
    }

    pub fn stop(&self) {
        {
            let mut cmd = self.shared.cmd.lock().unwrap();
            cmd.stopping = true;
            cmd.req_rebind = false;
            cmd.req_volume_refresh = false;
            cmd.req_power = false;
            cmd.req_volume_pct = None;
            cmd.req_mute_toggles = 0;
        }
        self.shared.cmd_cv.notify_all();
        self.join_worker();
    }

    fn join_worker(&self) {
        let on_worker = {
            let tid = self.shared.worker_tid.lock().unwrap();
            *tid == Some(thread::current().id())
        };
        if on_worker {
            return;
        }
        let handle = self.worker.lock().unwrap().take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for DeviceBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

fn worker_loop(shared: Arc<Shared>) {
    *shared.worker_tid.lock().unwrap() = Some(thread::current().id());
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    worker_body(&shared);
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }
}

struct Pending {
    do_rebind: bool,
    do_volume_refresh: bool,
    do_power: bool,
    volume_pct: Option<i32>,
    mute_toggles: u32,
}

struct VolumeCallback {
    shared: Weak<Shared>,
}

implement_decl! {
    impl VolumeCallback as VolumeCallback_Impl: [IAudioEndpointVolumeCallback]
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, _pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if let Some(shared) = self.shared.upgrade() {
            if let Ok(mut cmd) = shared.cmd.lock() {
                if !cmd.stopping {
                    cmd.req_volume_refresh = true;
                    drop(cmd);
                    shared.signal();
                }
            }
        }
        Ok(())
    }
}

struct EndpointNotifyCallback {
    shared: Weak<Shared>,
}

implement_decl! {
    impl EndpointNotifyCallback as EndpointNotifyCallback_Impl: [IMMNotificationClient]
}

impl IMMNotificationClient_Impl for EndpointNotifyCallback_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        self.trigger_rebind();
        Ok(())
    }
    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        self.trigger_rebind();
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        _role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender {
            self.trigger_rebind();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        self.trigger_rebind();
        Ok(())
    }
}

impl EndpointNotifyCallback {
    fn trigger_rebind(&self) {
        if let Some(shared) = self.shared.upgrade() {
            if let Ok(mut cmd) = shared.cmd.lock() {
                if !cmd.stopping {
                    cmd.req_rebind = true;
                    drop(cmd);
                    shared.signal();
                }
            }
        }
    }
}

struct EndpointHandles {
    enumerator: Option<IMMDeviceEnumerator>,
    enumerator_notify: Option<IMMNotificationClient>,
    endpoint: Option<IMMDevice>,
    volume: Option<IAudioEndpointVolume>,
    volume_notify: Option<IAudioEndpointVolumeCallback>,
    shared: Weak<Shared>,
}

impl EndpointHandles {
    fn new(shared: Weak<Shared>) -> Self {
        Self {
            enumerator: None,
            enumerator_notify: None,
            endpoint: None,
            volume: None,
            volume_notify: None,
            shared,
        }
    }

    fn unregister_volume_notify(&mut self) {
        if let (Some(vol), Some(cb)) = (self.volume.as_ref(), self.volume_notify.take()) {
            let _ = unsafe { vol.UnregisterControlChangeNotify(&cb) };
        }
    }

    fn shutdown(&mut self) {
        self.unregister_volume_notify();
        self.volume = None;
        self.endpoint = None;
        if let (Some(enum_ref), Some(cb)) =
            (self.enumerator.as_ref(), self.enumerator_notify.take())
        {
            let _ = unsafe { enum_ref.UnregisterEndpointNotificationCallback(&cb) };
        }
        self.enumerator = None;
    }

    fn notifications_active(&self) -> bool {
        self.enumerator_notify.is_some() && (self.volume.is_none() || self.volume_notify.is_some())
    }

    fn rebind(&mut self) -> DeviceStatus {
        self.unregister_volume_notify();
        self.volume = None;
        self.endpoint = None;

        if self.enumerator.is_none() {
            self.enumerator = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(
                    &CLSID_MM_DEVICE_ENUMERATOR,
                    None::<&IUnknown>,
                    CLSCTX_INPROC_SERVER,
                )
                .ok()
            };
            if let Some(enumerator) = self.enumerator.as_ref() {
                if self.enumerator_notify.is_none() {
                    let cb: IMMNotificationClient = EndpointNotifyCallback {
                        shared: self.shared.clone(),
                    }
                    .into();
                    if unsafe { enumerator.RegisterEndpointNotificationCallback(&cb) }.is_ok() {
                        self.enumerator_notify = Some(cb);
                    }
                }
            }
        }
        let Some(enumerator) = self.enumerator.as_ref() else {
            return unavailable_audio_status();
        };

        // Strictly render (output) endpoints only; never capture/microphone.
        let endpoint = unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
        };
        let Ok(endpoint) = endpoint else {
            return unavailable_audio_status();
        };

        let output_name =
            read_friendly_name(&endpoint).unwrap_or_else(|| "Default output".to_string());

        let volume_iface = unsafe {
            endpoint
                .Activate::<IAudioEndpointVolume>(CLSCTX_INPROC_SERVER, None)
                .ok()
        };
        let Some(vol) = volume_iface.as_ref() else {
            self.endpoint = Some(endpoint);
            return DeviceStatus {
                audio_available: false,
                volume_pct: 0,
                muted: false,
                output_name,
                ..DeviceStatus::default()
            };
        };

        let level = unsafe { vol.GetMasterVolumeLevelScalar() };
        let muted = unsafe { vol.GetMute() };
        let (ok, volume_pct, muted) = match (level, muted) {
            (Ok(level), Ok(muted)) => (true, volume_scalar_to_pct(level), muted.as_bool()),
            _ => (false, 0, false),
        };

        let vol_cb: IAudioEndpointVolumeCallback = VolumeCallback {
            shared: self.shared.clone(),
        }
        .into();
        if unsafe { vol.RegisterControlChangeNotify(&vol_cb) }.is_ok() {
            self.volume_notify = Some(vol_cb);
        }

        self.endpoint = Some(endpoint);
        self.volume = Some(vol.clone());
        DeviceStatus {
            audio_available: ok,
            volume_pct,
            muted,
            output_name,
            ..DeviceStatus::default()
        }
    }

    fn re_read_volume(&self) -> Option<(i32, bool)> {
        let vol = self.volume.as_ref()?;
        let level = unsafe { vol.GetMasterVolumeLevelScalar() }.ok()?;
        let muted = unsafe { vol.GetMute() }.ok()?;
        Some((volume_scalar_to_pct(level), muted.as_bool()))
    }

    fn apply_mute_toggles(&self, count: u32) {
        let Some(vol) = self.volume.as_ref() else {
            return;
        };
        for _ in 0..count {
            let Ok(muted) = (unsafe { vol.GetMute() }) else {
                break;
            };
            let _ = unsafe { vol.SetMute(!muted.as_bool(), std::ptr::null()) };
        }
    }

    fn apply_volume_pct(&self, pct: i32) {
        let Some(vol) = self.volume.as_ref() else {
            return;
        };
        let scalar = (pct.clamp(0, 100) as f32) / 100.0;
        let _ = unsafe { vol.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) };
    }
}

fn unavailable_audio_status() -> DeviceStatus {
    DeviceStatus {
        audio_available: false,
        volume_pct: 0,
        muted: false,
        output_name: String::new(),
        ..DeviceStatus::default()
    }
}

fn read_friendly_name(endpoint: &IMMDevice) -> Option<String> {
    unsafe {
        let props = endpoint.OpenPropertyStore(STGM_READ).ok()?;
        let key = PROPERTYKEY {
            fmtid: PKEY_DEVICE_FRIENDLY_NAME_FMTID,
            pid: PKEY_DEVICE_FRIENDLY_NAME_PID,
        };
        let mut var = props.GetValue(&key).ok()?;
        let mut result = None;
        let is_lpwstr = var.Anonymous.Anonymous.vt == VT_LPWSTR;
        if is_lpwstr {
            if let Ok(pw) = PropVariantToStringAlloc(&var) {
                if !pw.0.is_null() {
                    if let Ok(text) = pw.to_string() {
                        if !text.is_empty() {
                            result = Some(text);
                        }
                    }
                    CoTaskMemFree(Some(pw.0 as *const c_void));
                }
            }
        }
        let _ = PropVariantClear(&mut var);
        result
    }
}

fn worker_body(shared: &Arc<Shared>) {
    let mut local = DeviceStatus::default();
    let mut handles = EndpointHandles::new(Arc::downgrade(shared));
    let mut next_rebind = Instant::now();
    let mut next_power = Instant::now();

    loop {
        let rebind_interval = if handles.notifications_active() {
            REBIND_FALLBACK_WITH_NOTIFY
        } else {
            REBIND_FALLBACK_NO_NOTIFY
        };
        let power_interval = if local.brightness_supported {
            POWER_FALLBACK_WITH_BRIGHTNESS
        } else {
            POWER_FALLBACK_POWER_ONLY
        };
        let pending = wait_for_work(
            shared,
            &mut next_rebind,
            &mut next_power,
            rebind_interval,
            power_interval,
        );
        let Some(pending) = pending else {
            break;
        };

        let mut candidate = local.clone();

        if pending.do_rebind {
            let fresh = handles.rebind();
            candidate.audio_available = fresh.audio_available;
            candidate.volume_pct = fresh.volume_pct;
            candidate.muted = fresh.muted;
            candidate.output_name = fresh.output_name;
        } else if pending.do_volume_refresh {
            if let Some((volume_pct, muted)) = handles.re_read_volume() {
                candidate.audio_available = true;
                candidate.volume_pct = volume_pct;
                candidate.muted = muted;
            }
        }

        if pending.do_power {
            let power = query_power_and_brightness();
            candidate.has_battery = power.has_battery;
            candidate.battery_pct = power.battery_pct;
            candidate.charging = power.charging;
            candidate.brightness_supported = power.brightness_supported;
            candidate.brightness_pct = power.brightness_pct;
        }

        let mut commands_applied = false;
        if pending.mute_toggles > 0 {
            handles.apply_mute_toggles(pending.mute_toggles);
            commands_applied = true;
        }
        if let Some(pct) = pending.volume_pct {
            handles.apply_volume_pct(pct);
            commands_applied = true;
        }
        if commands_applied {
            if let Some((volume_pct, muted)) = handles.re_read_volume() {
                candidate.audio_available = true;
                candidate.volume_pct = volume_pct;
                candidate.muted = muted;
            } else if pending.do_rebind {
                candidate.audio_available = false;
                candidate.volume_pct = 0;
                candidate.muted = false;
            }
        }

        shared.publish_if_changed(&mut local, candidate);
    }

    handles.shutdown();
}

fn wait_for_work(
    shared: &Arc<Shared>,
    next_rebind: &mut Instant,
    next_power: &mut Instant,
    rebind_interval: Duration,
    power_interval: Duration,
) -> Option<Pending> {
    let mut cmd = shared.cmd.lock().unwrap();
    loop {
        if cmd.stopping {
            return None;
        }
        let now = Instant::now();
        let rebind_due = now >= *next_rebind;
        let power_due = now >= *next_power;
        let has_command = cmd.req_rebind
            || cmd.req_volume_refresh
            || cmd.req_power
            || rebind_due
            || power_due
            || cmd.req_volume_pct.is_some()
            || cmd.req_mute_toggles > 0;
        if has_command {
            let do_rebind = cmd.req_rebind || rebind_due;
            let do_volume_refresh = cmd.req_volume_refresh;
            let do_power = cmd.req_power || power_due;
            let volume_pct = cmd.req_volume_pct.take();
            let mute_toggles = std::mem::take(&mut cmd.req_mute_toggles);
            cmd.req_rebind = false;
            cmd.req_volume_refresh = false;
            cmd.req_power = false;
            if do_rebind {
                *next_rebind = now + rebind_interval;
            }
            if do_power {
                *next_power = now + power_interval;
            }
            return Some(Pending {
                do_rebind,
                do_volume_refresh,
                do_power,
                volume_pct,
                mute_toggles,
            });
        }

        let sleep_until = if *next_rebind <= *next_power {
            *next_rebind
        } else {
            *next_power
        };
        let timeout = sleep_until.saturating_duration_since(Instant::now());
        let (guard, _) = shared.cmd_cv.wait_timeout(cmd, timeout).unwrap();
        cmd = guard;
    }
}

struct PowerAndBrightness {
    has_battery: bool,
    battery_pct: i32,
    charging: bool,
    brightness_supported: bool,
    brightness_pct: i32,
}

fn query_power_and_brightness() -> PowerAndBrightness {
    let (has_battery, battery_pct, charging) = query_battery();
    let (brightness_supported, brightness_pct) = query_brightness();
    PowerAndBrightness {
        has_battery,
        battery_pct,
        charging,
        brightness_supported,
        brightness_pct,
    }
}

fn query_battery() -> (bool, i32, bool) {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_err() {
        return (false, 0, false);
    }
    parse_battery_status(&sps)
}

fn parse_battery_status(sps: &SYSTEM_POWER_STATUS) -> (bool, i32, bool) {
    let flags = sps.BatteryFlag;
    const BATTERY_FLAG_NO_BATTERY: u8 = 0x80;
    const BATTERY_FLAG_CHARGING: u8 = 0x08;
    if flags == 0xFF || (flags & BATTERY_FLAG_NO_BATTERY) != 0 {
        return (false, 0, false);
    }
    let pct = (sps.BatteryLifePercent.min(100)) as i32;
    let charging = sps.ACLineStatus == 1 || (flags & BATTERY_FLAG_CHARGING) != 0;
    (true, pct, charging)
}

fn query_brightness() -> (bool, i32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if mon.0.is_null() {
            return (false, 0);
        }
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err() || count == 0 {
            return (false, 0);
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(mon, &mut monitors).is_err() {
            return (false, 0);
        }
        let mut supported = false;
        let mut out_pct = 0;
        if !monitors.is_empty() {
            let mut min_b = 0u32;
            let mut cur_b = 0u32;
            let mut max_b = 0u32;
            let ok = GetMonitorBrightness(
                monitors[0].hPhysicalMonitor,
                &mut min_b,
                &mut cur_b,
                &mut max_b,
            );
            if ok != 0 && max_b > min_b {
                supported = true;
                out_pct = brightness_to_pct(cur_b, min_b, max_b);
            }
        }
        let _ = DestroyPhysicalMonitors(&monitors);
        (supported, out_pct)
    }
}

fn volume_scalar_to_pct(scalar: f32) -> i32 {
    if !scalar.is_finite() {
        return 0;
    }
    ((scalar * 100.0).round() as i32).clamp(0, 100)
}

fn brightness_to_pct(current: u32, min: u32, max: u32) -> i32 {
    if max <= min {
        return 0;
    }
    let cur = current.clamp(min, max);
    let ratio = ((cur - min) as f64 * 100.0 / (max - min) as f64).round() as i32;
    ratio.clamp(0, 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_scalar_rounding_and_clamping() {
        assert_eq!(volume_scalar_to_pct(0.0), 0);
        assert_eq!(volume_scalar_to_pct(0.504), 50);
        assert_eq!(volume_scalar_to_pct(0.506), 51);
        assert_eq!(volume_scalar_to_pct(1.0), 100);
        assert_eq!(volume_scalar_to_pct(2.5), 100);
        assert_eq!(volume_scalar_to_pct(-0.5), 0);
        assert_eq!(volume_scalar_to_pct(f32::NAN), 0);
    }

    #[test]
    fn brightness_percentage_calculation() {
        assert_eq!(brightness_to_pct(50, 0, 100), 50);
        assert_eq!(brightness_to_pct(25, 0, 100), 25);
        assert_eq!(brightness_to_pct(60, 20, 100), 50);
        assert_eq!(brightness_to_pct(200, 0, 100), 100);
        assert_eq!(brightness_to_pct(10, 50, 50), 0);
    }

    #[test]
    fn battery_flag_parsing() {
        let mut sps = SYSTEM_POWER_STATUS::default();
        sps.BatteryFlag = 0xFF;
        assert_eq!(parse_battery_status(&sps), (false, 0, false));

        sps.BatteryFlag = 0x80 | 0x08;
        sps.ACLineStatus = 1;
        assert_eq!(parse_battery_status(&sps), (false, 0, false));

        sps.BatteryFlag = 0x08;
        sps.BatteryLifePercent = 42;
        sps.ACLineStatus = 0;
        assert_eq!(parse_battery_status(&sps), (true, 42, true));

        sps.BatteryFlag = 0x01;
        sps.BatteryLifePercent = 255;
        sps.ACLineStatus = 1;
        assert_eq!(parse_battery_status(&sps), (true, 100, true));

        sps.BatteryFlag = 0x00;
        sps.BatteryLifePercent = 65;
        sps.ACLineStatus = 0;
        assert_eq!(parse_battery_status(&sps), (true, 65, false));
    }

    #[test]
    fn lifecycle_and_snapshot_do_not_panic() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cb_calls = Arc::clone(&calls);
        let bridge = DeviceBridge::new(move || {
            cb_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let initial = bridge.snapshot();
        assert!(initial.volume_pct >= 0 && initial.volume_pct <= 100);

        bridge.refresh_audio_endpoint();
        bridge.refresh_power_and_brightness();
        thread::sleep(Duration::from_millis(150));

        let snap = bridge.snapshot();
        assert!(snap.volume_pct >= 0 && snap.volume_pct <= 100);
        assert!(snap.battery_pct >= 0 && snap.battery_pct <= 100);
        assert!(snap.brightness_pct >= 0 && snap.brightness_pct <= 100);
        if snap.audio_available {
            assert!(!snap.output_name.is_empty());
        }

        bridge.stop();
        bridge.stop();
        // New requests after stop are ignored.
        bridge.refresh_audio_endpoint();
        assert_eq!(bridge.snapshot(), snap);
    }

    #[test]
    fn drop_without_stop_is_clean() {
        let bridge = DeviceBridge::new(|| {});
        let _ = bridge.snapshot();
    }
}
