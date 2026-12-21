use super::{win32, Error, RadioType};
use crate::{core::model::Peripheral, platform::device::read_bt_batteries};
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{GUID, HSTRING},
    Devices::{
        Bluetooth::{
            BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
            GenericAttributeProfile::{
                GattSession, GattSessionStatus, GattSessionStatusChangedEventArgs,
            },
        },
        Enumeration::{DeviceInformation, DevicePairingResultStatus, DeviceWatcher},
    },
    Foundation::TypedEventHandler,
    Win32::Devices::Bluetooth::{
        BluetoothGetDeviceInfo, BluetoothSetServiceState, BLUETOOTH_DEVICE_INFO,
        BLUETOOTH_SERVICE_DISABLE, BLUETOOTH_SERVICE_ENABLE,
    },
};

#[derive(Clone)]
pub(crate) struct Device {
    pub name: String,
    pub connected: bool,
    pub audio: bool,
    pub battery: Option<u8>,
    pub can_switch: bool,
    id: HSTRING,
    address: Option<u64>,
    le: bool,
}

#[cfg(test)]
impl Device {
    pub(crate) fn fixture(name: &str, connected: bool, audio: bool) -> Self {
        Self {
            name: name.into(),
            connected,
            audio,
            battery: connected.then_some(76),
            can_switch: true,
            id: HSTRING::from(name),
            address: None,
            le: false,
        }
    }
}

fn transport_address(id: &HSTRING) -> Option<u64> {
    let id = id.to_string_lossy();
    let suffix = id.rsplit('-').next()?.replace(':', "");
    (suffix.len() == 12)
        .then(|| u64::from_str_radix(&suffix, 16).ok())
        .flatten()
}

fn classic_info(address: u64) -> Result<BLUETOOTH_DEVICE_INFO, Error> {
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    info.Address.Anonymous.ullLong = address;
    win32(unsafe { BluetoothGetDeviceInfo(None, &mut info) })?;
    Ok(info)
}

fn describe(item: &DeviceInformation, le: bool, connected: bool) -> Option<Device> {
    let id = item.Id().ok()?;
    let name = item.Name().ok()?.to_string_lossy();
    if name.trim().is_empty() {
        return None;
    }
    let address = transport_address(&id);
    let classic = (!le).then(|| classic_info(address?).ok()).flatten();
    // Class of Device major class 0x04 is Audio/Video. A2DP availability
    // is still checked by Windows when a media service is requested.
    let audio = classic.is_some_and(|info| (info.ulClassofDevice >> 8) & 0x1f == 4);
    Some(Device {
        name,
        id,
        address,
        le,
        connected,
        audio,
        battery: None,
        can_switch: audio || (le && !connected),
    })
}

struct Discovery(DeviceWatcher, i64);

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.0.Stop();
        let _ = self.0.RemoveAdded(self.1);
    }
}

fn discover() -> Result<Vec<Device>, Error> {
    let (send, receive) = mpsc::channel();
    let mut watches = Vec::new();
    let mut error = Error::Unavailable;
    for (le, filter) in [
        (
            false,
            BluetoothDevice::GetDeviceSelectorFromPairingState(false),
        ),
        (
            true,
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(false),
        ),
    ] {
        let start = || -> windows::core::Result<Discovery> {
            let watcher = DeviceInformation::CreateWatcherAqsFilter(&filter?)?;
            let tx = send.clone();
            let token = watcher.Added(
                &TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, item| {
                    if let Some(item) = item.as_ref() {
                        if item.Pairing().and_then(|p| p.CanPair()).unwrap_or(false) {
                            if let Some(device) = describe(item, le, false) {
                                let _ = tx.send(device);
                            }
                        }
                    }
                    Ok(())
                }),
            )?;
            let discovery = Discovery(watcher, token);
            discovery.0.Start()?;
            Ok(discovery)
        };
        match start() {
            Ok(watch) => watches.push(watch),
            Err(err) => error = err.into(),
        }
    }
    if watches.is_empty() {
        return Err(error);
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut devices: Vec<Device> = Vec::new();
    while let Ok(device) = receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        if !devices
            .iter()
            .any(|d| d.id == device.id || d.address.is_some() && d.address == device.address)
        {
            devices.push(device);
        }
        if devices.len() == 64 || Instant::now() >= deadline {
            break;
        }
    }
    Ok(devices)
}

pub(super) fn list(nearby: bool, connections: &Connections) -> Result<Vec<Device>, Error> {
    if super::radio_status(RadioType::Bluetooth)? != Some(true) {
        return Ok(Vec::new());
    }
    if nearby {
        let mut devices = discover()?;
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        return Ok(devices);
    }
    let mut devices = Vec::new();
    let mut failure = None;
    let mut succeeded = false;
    let connected = BluetoothConnectionStatus::Connected;
    for (le, paired, linked) in [
        (
            false,
            BluetoothDevice::GetDeviceSelectorFromPairingState(true),
            BluetoothDevice::GetDeviceSelectorFromConnectionStatus(connected),
        ),
        (
            true,
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(connected),
        ),
    ] {
        let linked: Vec<_> = linked
            .and_then(|filter| DeviceInformation::FindAllAsyncAqsFilter(&filter))
            .and_then(|op| op.join())
            .ok()
            .into_iter()
            .flat_map(|items| items.into_iter())
            .filter_map(|item| item.Id().ok())
            .collect();
        match paired
            .and_then(|filter| DeviceInformation::FindAllAsyncAqsFilter(&filter))
            .and_then(|op| op.join())
        {
            Ok(items) => {
                succeeded = true;
                for item in items {
                    let Ok(id) = item.Id() else { continue };
                    if let Some(mut device) = describe(&item, le, linked.contains(&id)) {
                        if connections.0.contains_key(&id.to_string_lossy()) {
                            device.can_switch = true;
                        }
                        devices.push(device);
                    }
                }
            }
            Err(error) => failure = Some(Error::from(error)),
        }
    }
    if !succeeded {
        return Err(failure.unwrap_or(Error::Unavailable));
    }

    let mut peripherals: Vec<_> = devices
        .iter()
        .filter(|d| d.connected)
        .filter_map(|d| {
            Some(Peripheral {
                id: format!("{:012x}", d.address?),
                name: d.name.clone(),
                mouse: false,
                battery: None,
            })
        })
        .collect();
    read_bt_batteries(&mut peripherals);
    for device in &mut devices {
        if let Some(address) = device.address {
            let id = format!("{address:012x}");
            device.battery = peripherals
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.battery);
        }
    }
    devices
        .sort_by(|a, b| (!a.connected, !a.audio, &a.name).cmp(&(!b.connected, !b.audio, &b.name)));
    Ok(devices)
}

pub(super) fn pair(device: &Device) -> Result<(), Error> {
    let info = DeviceInformation::CreateFromIdAsync(&device.id)?.join()?;
    let pairing = info.Pairing()?;
    if pairing.IsPaired()? {
        return Ok(());
    }
    // Basic pairing delegates only the required consent, confirmation, or PIN
    // ceremony to Windows. Gogo never captures a Bluetooth pairing secret.
    let result = pairing.PairAsync()?.join()?;
    match result.Status()? {
        DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => Ok(()),
        DevicePairingResultStatus::AccessDenied => Err(Error::Denied),
        DevicePairingResultStatus::PairingCanceled
        | DevicePairingResultStatus::RejectedByHandler => Err(Error::Canceled),
        DevicePairingResultStatus::AuthenticationTimeout => Err(Error::TimedOut),
        _ => Err(Error::Failed),
    }
}

#[derive(Default)]
pub(super) struct Connections(HashMap<String, GattSession>);

impl Connections {
    pub(super) fn set(&mut self, device: &Device, connected: bool) -> Result<(), Error> {
        if device.le {
            self.set_le(device, connected)
        } else if device.audio {
            self.set_audio(device, connected)
        } else {
            Err(Error::Unavailable)
        }
    }

    fn set_le(&mut self, device: &Device, connected: bool) -> Result<(), Error> {
        let id = device.id.to_string_lossy();
        if !connected {
            let session = self.0.remove(&id).ok_or(Error::Unavailable)?;
            session.Close()?;
            return Ok(());
        }
        if self.0.contains_key(&id) {
            return Ok(());
        }
        let remote = BluetoothLEDevice::FromIdAsync(&device.id)?.join()?;
        let session = GattSession::FromDeviceIdAsync(&remote.BluetoothDeviceId()?)?.join()?;
        if !session.CanMaintainConnection()? {
            return Err(Error::Unavailable);
        }
        let (send, receive) = mpsc::channel();
        let token = session.SessionStatusChanged(&TypedEventHandler::<
            GattSession,
            GattSessionStatusChangedEventArgs,
        >::new(move |_, args| {
            if args.as_ref().and_then(|a| a.Status().ok()) == Some(GattSessionStatus::Active) {
                let _ = send.send(());
            }
            Ok(())
        }))?;
        let wait = (|| -> Result<(), Error> {
            session.SetMaintainConnection(true)?;
            if session.SessionStatus()? != GattSessionStatus::Active {
                receive
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(|_| Error::TimedOut)?;
            }
            Ok(())
        })();
        let _ = session.RemoveSessionStatusChanged(token);
        if let Err(error) = wait {
            let _ = session.Close();
            return Err(error);
        }
        self.0.insert(id, session);
        Ok(())
    }

    fn set_audio(&self, device: &Device, connected: bool) -> Result<(), Error> {
        const AUDIO_SINK: GUID = GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb);
        let info = classic_info(device.address.ok_or(Error::Unavailable)?)?;
        let flag = if connected {
            BLUETOOTH_SERVICE_ENABLE
        } else {
            BLUETOOTH_SERVICE_DISABLE
        };
        win32(unsafe { BluetoothSetServiceState(None, &info, &AUDIO_SINK, flag) })
    }

    pub(super) fn clear(&mut self) {
        for (_, session) in self.0.drain() {
            let _ = session.Close();
        }
    }
}

impl Drop for Connections {
    fn drop(&mut self) {
        self.clear();
    }
}
