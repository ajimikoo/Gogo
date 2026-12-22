//! Device bridge: WASAPI output volume/mute, battery, brightness (worker thread).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle, Thread};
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

use crate::core::model::{DeviceAction, DeviceStatus, Peripheral};
use crate::runtime::metrics;
use windows::Win32::Media::Audio::{eCapture, DEVICE_STATE_ACTIVE};
use windows::{
    core::{Interface, HSTRING},
    Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
        Enumeration::DeviceInformation,
        Radios::{Radio, RadioKind, RadioState},
    },
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotificationManager, ToastNotificationMode},
};

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const PKEY_DEVICE_FRIENDLY_NAME_FMTID: GUID =
    GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
const PKEY_DEVICE_FRIENDLY_NAME_PID: u32 = 14;

const REBIND_FALLBACK_WITH_NOTIFY: Duration = Duration::from_secs(60);
const REBIND_FALLBACK_NO_NOTIFY: Duration = Duration::from_secs(5);
const POWER_FALLBACK_WITH_BRIGHTNESS: Duration = Duration::from_secs(10);
const POWER_FALLBACK_POWER_ONLY: Duration = Duration::from_secs(30);

/// Pure notification health state used to compute deterministic fallback delays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NotificationHealth {
    enumerator_notify_ok: bool,
    endpoint_present: bool,
    volume_available: bool,
    volume_notify_ok: bool,
}

impl NotificationHealth {
    /// Notifications are healthy when endpoint-change callbacks are active and,
    /// if an audio output endpoint exists, its volume-change callback is also registered.
    fn is_healthy(self) -> bool {
        if !self.enumerator_notify_ok {
            return false;
        }
        if !self.endpoint_present {
            return true;
        }
        self.volume_available && self.volume_notify_ok
    }
}

fn compute_rebind_fallback_delay(health: NotificationHealth) -> Duration {
    if health.is_healthy() {
        REBIND_FALLBACK_WITH_NOTIFY
    } else {
        REBIND_FALLBACK_NO_NOTIFY
    }
}

fn compute_power_fallback_delay(brightness_supported: bool, panel_visible: bool) -> Duration {
    if brightness_supported && panel_visible {
        POWER_FALLBACK_WITH_BRIGHTNESS
    } else {
        POWER_FALLBACK_POWER_ONLY
    }
}

/// Pure helper demonstrating register-before-read ordering for WASAPI volume
/// initialization so concurrent notifications arriving during startup are never lost.
fn register_then_read_volume<Reg, Read>(register: Reg, read: Read) -> (bool, Option<(i32, bool)>)
where
    Reg: FnOnce() -> bool,
    Read: FnOnce() -> Option<(i32, bool)>,
{
    let notify_ok = register();
    let state = read();
    (notify_ok, state)
}

#[derive(Default)]
struct Commands {
    actions: Vec<DeviceAction>,
    req_volume_pct: Option<i32>,
    req_mute_toggles: u32,
}

struct Shared {
    status: Mutex<DeviceStatus>,
    cmd: Mutex<Commands>,
    stopping: AtomicBool,
    dirty_rebind: AtomicBool,
    dirty_volume: AtomicBool,
    dirty_wireless: AtomicBool,
    dirty_power: AtomicBool,
    device_panel_visible: AtomicBool,

    on_update: Box<dyn Fn() + Send + Sync>,
    worker_thread: OnceLock<Thread>,
}

impl Shared {
    fn signal(&self) {
        if let Some(worker) = self.worker_thread.get() {
            worker.unpark();
        }
    }

    /// Lock-free notification path safe to call from arbitrary WASAPI COM threads.
    fn notify_volume_changed(&self) {
        if !self.stopping.load(Ordering::Acquire) {
            self.dirty_volume.store(true, Ordering::Release);
            self.signal();
        }
    }

    /// Lock-free notification path safe to call from arbitrary WASAPI COM threads.
    fn notify_endpoint_changed(&self) {
        if !self.stopping.load(Ordering::Acquire) {
            self.dirty_rebind.store(true, Ordering::Release);
            self.signal();
        }
    }

    fn publish_if_changed(&self, local: &mut DeviceStatus, candidate: DeviceStatus) {
        if self.stopping.load(Ordering::Acquire) || *local == candidate {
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
            cmd: Mutex::new(Commands::default()),
            stopping: AtomicBool::new(false),
            dirty_rebind: AtomicBool::new(true),
            dirty_volume: AtomicBool::new(false),
            dirty_wireless: AtomicBool::new(true),
            dirty_power: AtomicBool::new(true),
            device_panel_visible: AtomicBool::new(false),

            on_update: Box::new(on_update),
            worker_thread: OnceLock::new(),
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

    /// Notify the worker whether the expanded Device panel is currently visible.
    ///
    /// DDC/CI brightness polling is suspended while hidden and refreshed on demand
    /// whenever the Device panel becomes visible.
    pub fn set_device_panel_visible(&self, visible: bool) {
        let prev = self
            .shared
            .device_panel_visible
            .swap(visible, Ordering::AcqRel);
        if visible != prev && !self.shared.stopping.load(Ordering::Acquire) {
            if visible {
                self.shared.dirty_wireless.store(true, Ordering::Release);
                self.shared.dirty_power.store(true, Ordering::Release);
                self.shared.dirty_rebind.store(true, Ordering::Release);
            }
            self.shared.signal();
        }
    }

    pub fn refresh_power_and_brightness(&self) {
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        self.shared.dirty_power.store(true, Ordering::Release);
        self.shared.signal();
    }

    pub fn refresh_wireless(&self) {
        self.shared.dirty_wireless.store(true, Ordering::Release);
        self.shared.signal();
    }
    pub fn refresh_audio_endpoint(&self) {
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        self.shared.dirty_rebind.store(true, Ordering::Release);
        self.shared.signal();
    }

    pub fn toggle_mute(&self) {
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        let mut cmd = self.shared.cmd.lock().unwrap();
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        cmd.req_mute_toggles = cmd.req_mute_toggles.saturating_add(1);
        drop(cmd);
        self.shared.signal();
    }

    pub fn set_volume_pct(&self, pct: i32) {
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        let mut cmd = self.shared.cmd.lock().unwrap();
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        cmd.req_volume_pct = Some(pct.clamp(0, 100));
        drop(cmd);
        self.shared.signal();
    }

    pub fn action(&self, action: DeviceAction) {
        if self.shared.stopping.load(Ordering::Acquire) {
            return;
        }
        let mut cmd = self.shared.cmd.lock().unwrap();
        if matches!(action, DeviceAction::Brightness(_)) {
            cmd.actions
                .retain(|a| !matches!(a, DeviceAction::Brightness(_)));
        }
        cmd.actions.push(action);
        drop(cmd);
        self.shared.signal();
    }
    pub fn stop(&self) {
        self.shared.stopping.store(true, Ordering::Release);
        self.shared.dirty_rebind.store(false, Ordering::Release);
        self.shared.dirty_volume.store(false, Ordering::Release);
        self.shared.dirty_power.store(false, Ordering::Release);
        {
            let mut cmd = self.shared.cmd.lock().unwrap();
            cmd.req_volume_pct = None;
            cmd.req_mute_toggles = 0;
        }
        self.shared.signal();
        self.join_worker();
    }

    fn join_worker(&self) {
        if self
            .shared
            .worker_thread
            .get()
            .is_some_and(|worker| worker.id() == thread::current().id())
        {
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
    let _ = shared.worker_thread.set(thread::current());
    // The desktop host keeps WinRT initialized across service restarts. The
    // test harness has no host, but reuses process-wide WinRT factory caches.
    #[cfg(test)]
    {
        static TEST_MTA: std::sync::Once = std::sync::Once::new();
        TEST_MTA.call_once(|| {
            let _cookie = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() }
                .expect("initialize test process MTA");
        });
    }
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    worker_body(&shared);
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }
}

struct Pending {
    actions: Vec<DeviceAction>,
    do_rebind: bool,
    do_volume_refresh: bool,
    do_wireless: bool,
    do_power: bool,
    explicit_power_refresh: bool,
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
            shared.notify_volume_changed();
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
        self.trigger_rebind();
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
        if flow == eRender || flow == eCapture {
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
            shared.notify_endpoint_changed();
        }
    }
}

struct EndpointHandles {
    enumerator: Option<IMMDeviceEnumerator>,
    enumerator_notify: Option<IMMNotificationClient>,
    endpoint: Option<IMMDevice>,
    mic: Option<IAudioEndpointVolume>,
    mic_cb: Option<IAudioEndpointVolumeCallback>,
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
            mic: None,
            mic_cb: None,
            volume: None,
            volume_notify: None,
            shared,
        }
    }

    fn unregister_volume_notify(&mut self) {
        if let (Some(m), Some(cb)) = (self.mic.take(), self.mic_cb.take()) {
            let _ = unsafe { m.UnregisterControlChangeNotify(&cb) };
        }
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

    fn notification_health(&self) -> NotificationHealth {
        NotificationHealth {
            enumerator_notify_ok: self.enumerator_notify.is_some(),
            endpoint_present: self.endpoint.is_some(),
            volume_available: self.volume.is_some(),
            volume_notify_ok: self.volume_notify.is_some(),
        }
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
        }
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
        let Some(enumerator) = self.enumerator.as_ref() else {
            return unavailable_audio_status();
        };

        // Capture endpoint control only. Never activate an audio client or open a stream.
        self.mic = unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eCapture, eConsole)
                .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_INPROC_SERVER, None))
                .ok()
        };
        if let Some(m) = &self.mic {
            let cb: IAudioEndpointVolumeCallback = VolumeCallback {
                shared: self.shared.clone(),
            }
            .into();
            if unsafe { m.RegisterControlChangeNotify(&cb) }.is_ok() {
                self.mic_cb = Some(cb);
            }
        }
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

        // Register notification callback BEFORE reading initial volume/mute so
        // any change arriving concurrently with initialization sets dirty_volume
        // and is never lost in a register-after-read race.
        let vol_cb: IAudioEndpointVolumeCallback = VolumeCallback {
            shared: self.shared.clone(),
        }
        .into();
        let (notify_ok, initial_vol) = register_then_read_volume(
            || unsafe { vol.RegisterControlChangeNotify(&vol_cb) }.is_ok(),
            || {
                let level = unsafe { vol.GetMasterVolumeLevelScalar() }.ok()?;
                let muted = unsafe { vol.GetMute() }.ok()?;
                Some((volume_scalar_to_pct(level), muted.as_bool()))
            },
        );
        if notify_ok {
            self.volume_notify = Some(vol_cb);
        }
        let (ok, volume_pct, muted) = match initial_vol {
            Some((pct, m)) => (true, pct, m),
            None => (false, 0, false),
        };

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

pub(super) fn read_friendly_name(endpoint: &IMMDevice) -> Option<String> {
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

fn settings(page: &str) {
    let uri = HSTRING::from(format!("ms-settings:{page}"));
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            None,
            &uri,
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

// Windows exposes endpoint enumeration through MMDevice, but switching the
// default requires the optional, undocumented PolicyConfig COM interface.
windows::core::imp::define_interface!(
    IPolicyConfig,
    PolicyTable,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
#[repr(C)]
pub struct PolicyTable {
    base: windows::core::IUnknown_Vtbl,
    preceding: [usize; 10],
    set_default: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> windows::core::HRESULT,
}
pub(super) fn endpoint_id(d: &IMMDevice) -> Option<String> {
    unsafe {
        let id = d.GetId().ok()?;
        let s = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast()));
        s
    }
}
fn cycle_output(h: &EndpointHandles) -> bool {
    let (Some(e), Some(current)) = (&h.enumerator, h.endpoint.as_ref().and_then(endpoint_id))
    else {
        return false;
    };
    unsafe {
        let Ok(list) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return false;
        };
        let ids: Vec<_> = (0..list.GetCount().unwrap_or(0))
            .filter_map(|i| endpoint_id(&list.Item(i).ok()?))
            .collect();
        let Some(index) = ids.iter().position(|s| s == &current) else {
            return false;
        };
        if ids.len() < 2 {
            return false;
        }
        set_default_output(&ids[(index + 1) % ids.len()])
    }
}

pub(super) fn set_default_output(id: &str) -> bool {
    let id = HSTRING::from(id);
    unsafe {
        let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(
            &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
            None::<&IUnknown>,
            CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        [eMultimedia, eConsole].into_iter().all(|role| {
            (policy.vtable().set_default)(policy.as_raw(), PCWSTR(id.as_ptr()), role).is_ok()
        })
    }
}

fn selectors() -> impl Iterator<Item = HSTRING> {
    let connected = BluetoothConnectionStatus::Connected;
    [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(connected),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(connected),
    ]
    .into_iter()
    .flatten()
}
fn changed<S: windows::core::RuntimeType + 'static, T: windows::core::RuntimeType + 'static>(
    shared: &Arc<Shared>,
) -> TypedEventHandler<S, T> {
    let weak = Arc::downgrade(shared);
    TypedEventHandler::new(move |_, _| {
        if let Some(s) = weak.upgrade() {
            s.dirty_wireless.store(true, Ordering::Release);
            s.signal();
        }
        Ok(())
    })
}
#[derive(Default)]
struct Subscriptions(Vec<Box<dyn FnOnce()>>);
impl Drop for Subscriptions {
    fn drop(&mut self) {
        for revoke in self.0.drain(..) {
            revoke();
        }
    }
}
fn subscribe_devices(shared: &Arc<Shared>) -> Subscriptions {
    let mut subs = Subscriptions::default();
    for selector in selectors() {
        if let Ok(w) = DeviceInformation::CreateWatcherAqsFilter(&selector) {
            let added = w.Added(&changed(shared));
            let removed = w.Removed(&changed(shared));
            let updated = w.Updated(&changed(shared));
            let _ = w.Start();
            subs.0.push(Box::new(move || {
                if let Ok(t) = added {
                    let _ = w.RemoveAdded(t);
                }
                if let Ok(t) = removed {
                    let _ = w.RemoveRemoved(t);
                }
                if let Ok(t) = updated {
                    let _ = w.RemoveUpdated(t);
                }
                let _ = w.Stop();
            }));
        }
    }
    if let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.join()) {
        for r in radios {
            if let Ok(t) = r.StateChanged(&changed(shared)) {
                subs.0.push(Box::new(move || {
                    let _ = r.RemoveStateChanged(t);
                }));
            }
        }
    }
    if let Ok(m) = ToastNotificationManager::GetDefault() {
        if let Ok(t) = m.NotificationModeChanged(&changed(shared)) {
            subs.0.push(Box::new(move || {
                let _ = m.RemoveNotificationModeChanged(t);
            }));
        }
    }
    subs
}

fn refresh_wireless(d: &mut DeviceStatus) {
    d.dnd = ToastNotificationManager::GetDefault()
        .and_then(|m| m.NotificationMode())
        .ok()
        .map(|m| m != ToastNotificationMode::Unrestricted);
    d.wifi = None;
    d.bluetooth = None;
    if let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.join()) {
        for r in radios {
            let (Ok(kind), Ok(state)) = (r.Kind(), r.State()) else {
                continue;
            };
            let slot = match kind {
                RadioKind::WiFi => &mut d.wifi,
                RadioKind::Bluetooth => &mut d.bluetooth,
                _ => continue,
            };
            *slot = Some(slot.unwrap_or(false) || state == RadioState::On);
        }
    }
    let mut devices = Vec::<Peripheral>::new();
    if d.bluetooth != Some(false) {
        for selector in selectors() {
            if let Ok(list) =
                DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|op| op.join())
            {
                for item in list {
                    let (Ok(name), Ok(id)) = (item.Name(), item.Id()) else {
                        continue;
                    };
                    let name = name.to_string_lossy();
                    let id = id.to_string_lossy().to_ascii_lowercase();
                    let address = id.rsplit('-').next().unwrap_or_default().replace(':', "");
                    let id =
                        if address.len() == 12 && address.bytes().all(|b| b.is_ascii_hexdigit()) {
                            address
                        } else {
                            id
                        };
                    if name.is_empty() || devices.iter().any(|p| p.id == id) {
                        continue;
                    }
                    let mouse = name.to_lowercase().contains("mouse");
                    devices.push(Peripheral {
                        id,
                        name,
                        mouse,
                        battery: None,
                    });
                }
            }
        }
    }
    devices.sort_by(|a, b| a.id.cmp(&b.id));
    if !devices.is_empty() {
        read_bt_batteries(&mut devices);
    }
    d.peripherals = devices;
}

pub(super) fn read_bt_batteries(devices: &mut [Peripheral]) {
    use windows::Win32::{
        Devices::{DeviceAndDriverInstallation::*, Properties::DEVPROP_TYPE_BYTE},
        Foundation::DEVPROPKEY,
    };
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    unsafe {
        for bus in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
            let bus = HSTRING::from(bus);
            let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
            let mut len = 0;
            if CM_Get_Device_ID_List_SizeW(&mut len, &bus, flags) != CR_SUCCESS {
                continue;
            }
            let mut ids = vec![0; len as usize];
            if CM_Get_Device_ID_ListW(&bus, &mut ids, flags) != CR_SUCCESS {
                continue;
            }
            for raw in ids
                .split_inclusive(|v| *v == 0)
                .filter(|s| s.len() > 1 && s.last() == Some(&0))
            {
                let id = String::from_utf16_lossy(raw).to_ascii_lowercase();
                let Some(p) = devices
                    .iter_mut()
                    .find(|p| p.id.len() == 12 && id.contains(&p.id))
                else {
                    continue;
                };
                let mut node = 0;
                if CM_Locate_DevNodeW(&mut node, PCWSTR(raw.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
                    != CR_SUCCESS
                {
                    continue;
                }
                let mut ty = Default::default();
                let mut value = 0;
                let mut size = 1;
                if CM_Get_DevNode_PropertyW(node, &BATTERY, &mut ty, Some(&mut value), &mut size, 0)
                    == CR_SUCCESS
                    && ty == DEVPROP_TYPE_BYTE
                    && size == 1
                    && value <= 100
                {
                    p.battery = Some(value);
                }
            }
        }
    }
}

fn worker_body(shared: &Arc<Shared>) {
    let mut local = DeviceStatus::default();
    let mut handles = EndpointHandles::new(Arc::downgrade(shared));
    let mut next_rebind = Instant::now();
    let mut next_power = Instant::now();
    let mut brightness_probed = false;
    let _subscriptions = subscribe_devices(shared);

    while let Some(pending) = wait_for_work(shared, next_rebind, next_power) {
        metrics::record_worker_wakeup();

        let mut candidate = local.clone();

        let mut brightness = None;
        for action in pending.actions {
            match action {
                DeviceAction::Output => {
                    if cycle_output(&handles) {
                        shared.notify_endpoint_changed();
                    } else {
                        settings("sound")
                    }
                }
                DeviceAction::Wifi => settings("network-wifi"),
                DeviceAction::Bluetooth => settings("bluetooth"),
                DeviceAction::Dnd => settings("notifications"),
                DeviceAction::Mic => {
                    if let Some(m) = &handles.mic {
                        unsafe {
                            let _ = m
                                .GetMute()
                                .and_then(|v| m.SetMute(!v.as_bool(), std::ptr::null()));
                        }
                    }
                }
                DeviceAction::Brightness(p) => brightness = Some(p),
            }
        }
        if pending.do_rebind {
            let fresh = handles.rebind();
            candidate.audio_available = fresh.audio_available;
            candidate.volume_pct = fresh.volume_pct;
            candidate.muted = fresh.muted;
            candidate.output_name = fresh.output_name;
            // Compute next fallback deadline AFTER rebind determines callback registration status.
            next_rebind =
                Instant::now() + compute_rebind_fallback_delay(handles.notification_health());
        } else if pending.do_volume_refresh {
            if let Some((volume_pct, muted)) = handles.re_read_volume() {
                candidate.audio_available = true;
                candidate.volume_pct = volume_pct;
                candidate.muted = muted;
            }
        }

        candidate.mic_muted = handles
            .mic
            .as_ref()
            .and_then(|m| unsafe { m.GetMute().ok() })
            .map(|v| v.as_bool());
        if pending.do_wireless {
            refresh_wireless(&mut candidate);
        }
        if pending.do_power || brightness.is_some() {
            let panel_visible = shared.device_panel_visible.load(Ordering::Acquire);
            let query_ddc = brightness.is_some()
                || !brightness_probed
                || panel_visible
                || pending.explicit_power_refresh;
            let (has_battery, battery_pct, charging) = query_battery();
            candidate.has_battery = has_battery;
            candidate.battery_pct = battery_pct;
            candidate.charging = charging;
            if query_ddc {
                let (brightness_supported, brightness_pct) = if has_battery {
                    internal_brightness(brightness)
                } else {
                    None
                }
                .map_or_else(|| query_brightness(brightness), |v| (true, v));

                candidate.brightness_supported = brightness_supported;
                candidate.brightness_pct = brightness_pct;
                brightness_probed = true;
            }
            // Compute next power fallback deadline AFTER brightness capability & visibility are known.
            next_power = Instant::now()
                + compute_power_fallback_delay(candidate.brightness_supported, panel_visible);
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

fn take_pending_work(
    shared: &Shared,
    now: Instant,
    next_rebind: Instant,
    next_power: Instant,
) -> Option<Pending> {
    if shared.stopping.load(Ordering::Acquire) {
        return None;
    }
    let visible = shared.device_panel_visible.load(Ordering::Acquire);
    let rebind_due = visible && now >= next_rebind;
    let power_due = visible && now >= next_power;
    let req_rebind = shared.dirty_rebind.swap(false, Ordering::AcqRel);
    let req_volume_refresh = shared.dirty_volume.swap(false, Ordering::AcqRel);
    let do_wireless = shared.dirty_wireless.swap(false, Ordering::AcqRel) || power_due;
    let req_power = shared.dirty_power.swap(false, Ordering::AcqRel);

    let (volume_pct, mute_toggles, actions) = {
        let mut cmd = shared.cmd.lock().unwrap();
        (
            cmd.req_volume_pct.take(),
            std::mem::take(&mut cmd.req_mute_toggles),
            std::mem::take(&mut cmd.actions),
        )
    };

    let do_rebind = req_rebind || rebind_due;
    let do_volume_refresh = req_volume_refresh;
    let do_power = req_power || power_due;

    if do_wireless
        || !actions.is_empty()
        || do_rebind
        || do_volume_refresh
        || do_power
        || volume_pct.is_some()
        || mute_toggles > 0
    {
        Some(Pending {
            do_wireless,
            actions,
            do_rebind,
            do_volume_refresh,
            do_power,
            explicit_power_refresh: req_power,
            volume_pct,
            mute_toggles,
        })
    } else {
        None
    }
}

fn wait_for_work(shared: &Shared, next_rebind: Instant, next_power: Instant) -> Option<Pending> {
    loop {
        if shared.stopping.load(Ordering::Acquire) {
            return None;
        }
        let now = Instant::now();
        if let Some(pending) = take_pending_work(shared, now, next_rebind, next_power) {
            return Some(pending);
        }
        if shared.device_panel_visible.load(Ordering::Acquire) {
            thread::park_timeout(
                next_rebind
                    .min(next_power)
                    .saturating_duration_since(Instant::now()),
            );
        } else {
            // unpark retains a token even if a notification races this check.
            thread::park();
        }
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

// Built-in panels typically expose brightness via the monitor WMI provider
// instead of DDC/CI. Query only the active panel and confirm changes by reading it.
fn internal_brightness(target: Option<i32>) -> Option<i32> {
    use windows::core::{w, BSTR};
    use windows::Win32::System::{
        Com::{CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
        Variant::VARIANT,
        Wmi::*,
    };
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None::<&IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::default();
        let svc = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )
            .ok()?;
        // RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE using the current identity.
        CoSetProxyBlanket(
            &svc,
            10,
            0,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        let first = |class: &str| {
            let query = BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE"));
            let rows = svc
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &query,
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;
            let mut row = [None];
            let mut count = 0;
            rows.Next(750, &mut row, &mut count).ok().ok()?;
            row[0].take()
        };
        if let Some(level) = target {
            let methods = first("WmiMonitorBrightnessMethods")?;
            let mut path = VARIANT::default();
            methods
                .Get(w!("__RELPATH"), 0, &mut path, None, None)
                .ok()?;
            let mut class = None;
            svc.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                Default::default(),
                None,
                Some(&mut class),
                None,
            )
            .ok()?;
            let mut signature = None;
            let mut output = None;
            class?
                .GetMethod(w!("WmiSetBrightness"), 0, &mut signature, &mut output)
                .ok()?;
            let args = signature?.SpawnInstance(0).ok()?;
            args.Put(w!("Timeout"), 0, &VARIANT::from("0"), 0).ok()?;
            args.Put(
                w!("Brightness"),
                0,
                &VARIANT::from(level.clamp(0, 100) as u8),
                0,
            )
            .ok()?;
            svc.ExecMethod(
                &BSTR::try_from(&path).ok()?,
                &BSTR::from("WmiSetBrightness"),
                Default::default(),
                None,
                &args,
                None,
                None,
            )
            .ok()?;
        }
        let mut current = VARIANT::default();
        first("WmiMonitorBrightness")?
            .Get(w!("CurrentBrightness"), 0, &mut current, None, None)
            .ok()?;
        Some(u32::try_from(&current).ok()?.min(100) as i32)
    }
}
fn query_brightness(target: Option<i32>) -> (bool, i32) {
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
                if let Some(pct) = target {
                    let level = min_b
                        + ((max_b - min_b) as f64 * pct.clamp(0, 100) as f64 / 100.).round() as u32;
                    if windows::Win32::Devices::Display::SetMonitorBrightness(
                        monitors[0].hPhysicalMonitor,
                        level,
                    ) != 0
                    {
                        GetMonitorBrightness(
                            monitors[0].hPhysicalMonitor,
                            &mut min_b,
                            &mut cur_b,
                            &mut max_b,
                        );
                    }
                }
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
        let mut sps = SYSTEM_POWER_STATUS {
            BatteryFlag: 0xFF,
            ..Default::default()
        };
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
    fn notification_health_and_fallback_delays_cover_failure_missing_endpoint_and_recovery() {
        // 1. Enumerator callback registration failed -> 5s fallback.
        let enum_failed = NotificationHealth {
            enumerator_notify_ok: false,
            endpoint_present: true,
            volume_available: true,
            volume_notify_ok: true,
        };
        assert!(!enum_failed.is_healthy());
        assert_eq!(
            compute_rebind_fallback_delay(enum_failed),
            REBIND_FALLBACK_NO_NOTIFY
        );

        // 2. Endpoint present, volume callback registration failed -> 5s fallback.
        let vol_cb_failed = NotificationHealth {
            enumerator_notify_ok: true,
            endpoint_present: true,
            volume_available: true,
            volume_notify_ok: false,
        };
        assert!(!vol_cb_failed.is_healthy());
        assert_eq!(
            compute_rebind_fallback_delay(vol_cb_failed),
            REBIND_FALLBACK_NO_NOTIFY
        );

        // 3. Endpoint present, volume activation failed -> 5s fallback.
        let vol_missing = NotificationHealth {
            enumerator_notify_ok: true,
            endpoint_present: true,
            volume_available: false,
            volume_notify_ok: false,
        };
        assert!(!vol_missing.is_healthy());
        assert_eq!(
            compute_rebind_fallback_delay(vol_missing),
            REBIND_FALLBACK_NO_NOTIFY
        );

        // 4. Missing output endpoint while enumerator callback IS active -> 60s fallback
        // (hot-plug notifications will wake the worker immediately when an endpoint appears).
        let missing_endpoint = NotificationHealth {
            enumerator_notify_ok: true,
            endpoint_present: false,
            volume_available: false,
            volume_notify_ok: false,
        };
        assert!(missing_endpoint.is_healthy());
        assert_eq!(
            compute_rebind_fallback_delay(missing_endpoint),
            REBIND_FALLBACK_WITH_NOTIFY
        );

        // 5. Full recovery: enumerator + volume callbacks registered -> 60s fallback.
        let recovered = NotificationHealth {
            enumerator_notify_ok: true,
            endpoint_present: true,
            volume_available: true,
            volume_notify_ok: true,
        };
        assert!(recovered.is_healthy());
        assert_eq!(
            compute_rebind_fallback_delay(recovered),
            REBIND_FALLBACK_WITH_NOTIFY
        );

        // Power fallback polls brightness every 10s ONLY when supported AND Device panel is visible.
        assert_eq!(
            compute_power_fallback_delay(true, true),
            POWER_FALLBACK_WITH_BRIGHTNESS
        );
        assert_eq!(
            compute_power_fallback_delay(true, false),
            POWER_FALLBACK_POWER_ONLY
        );
        assert_eq!(
            compute_power_fallback_delay(false, true),
            POWER_FALLBACK_POWER_ONLY
        );
    }

    #[test]
    fn audio_callback_registers_before_initial_volume_read_preventing_race() {
        let events = std::cell::RefCell::new(Vec::new());
        let dirty = AtomicBool::new(false);
        let (notify_ok, state) = register_then_read_volume(
            || {
                events.borrow_mut().push("register_callback");
                dirty.store(true, Ordering::Release);
                true
            },
            || {
                events.borrow_mut().push("read_initial_volume");
                Some((64, false))
            },
        );
        assert!(notify_ok);
        assert_eq!(state, Some((64, false)));
        assert_eq!(
            *events.borrow(),
            vec!["register_callback", "read_initial_volume"]
        );
        assert!(dirty.load(Ordering::Acquire));
    }

    #[test]
    fn com_callback_notifications_are_lock_free_while_cmd_mutex_is_held() {
        let shared = Arc::new(Shared {
            status: Mutex::new(DeviceStatus::default()),
            cmd: Mutex::new(Commands::default()),
            stopping: AtomicBool::new(false),
            dirty_rebind: AtomicBool::new(false),
            dirty_volume: AtomicBool::new(false),
            dirty_wireless: AtomicBool::new(false),
            dirty_power: AtomicBool::new(false),
            device_panel_visible: AtomicBool::new(false),

            on_update: Box::new(|| {}),
            worker_thread: OnceLock::new(),
        });

        // Hold cmd mutex on the current thread to prove callback helpers never lock it.
        let _cmd_guard = shared.cmd.lock().unwrap();
        shared.notify_volume_changed();
        shared.notify_endpoint_changed();
        assert!(shared.dirty_volume.load(Ordering::Acquire));
        assert!(shared.dirty_rebind.load(Ordering::Acquire));
        drop(_cmd_guard);

        let future = Instant::now() + Duration::from_secs(60);
        let pending = take_pending_work(&shared, Instant::now(), future, future)
            .expect("atomic callback flags must produce pending work");
        assert!(pending.do_rebind);
        assert!(pending.do_volume_refresh);
        assert!(!pending.do_power);

        assert!(take_pending_work(&shared, future, future, future).is_none());
        // Once stopping is set, callbacks are ignored cleanly.
        shared.stopping.store(true, Ordering::Release);
        shared.notify_volume_changed();
        shared.notify_endpoint_changed();
        assert!(!shared.dirty_volume.load(Ordering::Acquire));
        assert!(!shared.dirty_rebind.load(Ordering::Acquire));
    }

    #[test]
    fn lifecycle_and_snapshot_do_not_panic() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let bridge = DeviceBridge::new(move || {
            let _ = tx.try_send(());
        });
        let initial = bridge.snapshot();
        assert!(initial.volume_pct >= 0 && initial.volume_pct <= 100);

        bridge.refresh_audio_endpoint();
        bridge.refresh_power_and_brightness();
        // Machines without any endpoints may never publish a change.
        let _ = rx.recv_timeout(Duration::from_secs(2));

        let snap = bridge.snapshot();
        assert!(snap.volume_pct >= 0 && snap.volume_pct <= 100);
        assert!(snap.battery_pct >= 0 && snap.battery_pct <= 100);
        assert!(snap.brightness_pct >= 0 && snap.brightness_pct <= 100);
        if snap.audio_available {
            assert!(!snap.output_name.is_empty());
        }

        bridge.stop();
        let snap = bridge.snapshot();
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
