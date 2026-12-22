//! On-demand native device operations. The island thread only sends requests and reads results.

mod bluetooth;
mod power;
mod wifi;

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::Duration,
};

use windows::{
    core::GUID,
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Foundation::TypedEventHandler,
    Win32::{
        Foundation::ERROR_ACCESS_DENIED,
        Media::Audio::{
            eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
    },
};

pub(crate) use bluetooth::Device as BluetoothDevice;
#[cfg(test)]
pub(crate) use power::Profile;
pub(crate) use power::{Power, PowerChoice, Strength};
pub(crate) use wifi::{Network, Security, Wifi};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Unavailable,
    Denied,
    Location,
    InvalidPassword,
    UnsupportedNetwork,
    Canceled,
    TimedOut,
    Failed,
}

impl From<windows::core::Error> for Error {
    fn from(error: windows::core::Error) -> Self {
        if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
            Self::Denied
        } else {
            Self::Failed
        }
    }
}

fn win32(code: u32) -> Result<(), Error> {
    match code {
        0 => Ok(()),
        5 => Err(Error::Denied),
        50 | 1168 => Err(Error::Unavailable),
        1223 => Err(Error::Canceled),
        1460 => Err(Error::TimedOut),
        _ => Err(Error::Failed),
    }
}

/// UTF-16 data that stays out of diagnostic snapshots and is cleared when discarded.
#[derive(Default)]
pub(crate) struct Secret(Vec<u16>);

impl Secret {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn push(&mut self, unit: u16) {
        if self.0.capacity() == 0 {
            self.0.reserve_exact(64);
        }
        self.0.push(unit);
    }

    pub(crate) fn pop(&mut self) {
        if let Some(last) = self.0.last_mut() {
            unsafe { std::ptr::write_volatile(last, 0) };
            self.0.pop();
        }
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        for unit in &mut self.0 {
            unsafe { std::ptr::write_volatile(unit, 0) };
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RadioType {
    Wifi,
    Bluetooth,
}

impl RadioType {
    fn kind(self) -> RadioKind {
        match self {
            Self::Wifi => RadioKind::WiFi,
            Self::Bluetooth => RadioKind::Bluetooth,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Output {
    pub id: String,
    pub name: String,
    pub active: bool,
}

pub(crate) enum Request {
    Power,
    SelectPower(PowerChoice),
    WifiStatus,
    WifiScan,
    WifiJoin(Box<Network>, Secret),
    WifiDisconnect(GUID),
    Radio(RadioType, bool),
    BluetoothList(bool),
    BluetoothPair(BluetoothDevice),
    BluetoothConnect(BluetoothDevice, bool),
    Audio,
    AudioSelect(String),
}

pub(crate) enum Data {
    Power(Power),
    Wifi(Wifi),
    Bluetooth(Vec<BluetoothDevice>, bool),
    Audio(Vec<Output>),
}

pub(crate) struct Reply {
    pub serial: u64,
    pub data: Option<Data>,
    pub error: Option<Error>,
}

struct ResultData {
    data: Option<Data>,
    error: Option<Error>,
}

pub(crate) struct Worker {
    queue: mpsc::SyncSender<(u64, u64, Request)>,
    epoch: Arc<AtomicU64>,
    pub replies: Receiver<Reply>,
}

impl Worker {
    pub(crate) fn start(notify: impl Fn() + Send + 'static) -> Option<Self> {
        let (queue, requests) = mpsc::sync_channel(4);
        let (reply, replies) = mpsc::channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let current = Arc::clone(&epoch);
        std::thread::Builder::new()
            .name("gogo-control-center".into())
            .spawn(move || {
                let apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
                let mut bluetooth = bluetooth::Connections::default();
                for (generation, serial, request) in requests {
                    if generation != current.load(Ordering::Acquire) {
                        continue;
                    }
                    let result = if apartment.is_ok() {
                        execute(request, &mut bluetooth)
                    } else {
                        Err(Error::Unavailable)
                    };
                    let ResultData { data, error } = match result {
                        Ok(update) => update,
                        Err(error) => ResultData {
                            data: None,
                            error: Some(error),
                        },
                    };
                    if reply
                        .send(Reply {
                            serial,
                            data,
                            error,
                        })
                        .is_err()
                    {
                        break;
                    }
                    notify();
                }
                drop(bluetooth);
                if apartment.is_ok() {
                    unsafe { RoUninitialize() };
                }
            })
            .ok()?;
        Some(Self {
            queue,
            replies,
            epoch,
        })
    }

    pub(crate) fn request(&self, serial: u64, request: Request) -> bool {
        let generation = self.epoch.load(Ordering::Acquire);
        self.queue.try_send((generation, serial, request)).is_ok()
    }

    pub(crate) fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }
}

fn execute(request: Request, bluetooth: &mut bluetooth::Connections) -> Result<ResultData, Error> {
    let mut error = None;
    let data = match request {
        Request::Power => Data::Power(power::read()),
        Request::SelectPower(choice) => {
            error = power::select(choice).err();
            Data::Power(power::read())
        }
        Request::WifiStatus => Data::Wifi(wifi::status(false)?),
        Request::WifiScan => Data::Wifi(wifi::scan()?),
        Request::WifiJoin(network, password) => {
            error = wifi::join(&network, password).err();
            Data::Wifi(wifi::status(true).map_err(|e| error.unwrap_or(e))?)
        }
        Request::WifiDisconnect(interface) => {
            error = wifi::disconnect(interface).err();
            Data::Wifi(wifi::status(true).map_err(|e| error.unwrap_or(e))?)
        }
        Request::Radio(kind, enabled) => {
            error = set_radio(kind, enabled).err();
            match kind {
                RadioType::Wifi => Data::Wifi(
                    wifi::status(error.is_none() && enabled)
                        .or_else(|_| wifi::status(false))
                        .map_err(|e| error.unwrap_or(e))?,
                ),
                RadioType::Bluetooth => {
                    if !enabled && error.is_none() {
                        bluetooth.clear();
                    }
                    Data::Bluetooth(bluetooth::list(false, bluetooth)?, false)
                }
            }
        }
        Request::BluetoothList(nearby) => {
            Data::Bluetooth(bluetooth::list(nearby, bluetooth)?, nearby)
        }
        Request::BluetoothPair(device) => {
            bluetooth::pair(&device)?;
            Data::Bluetooth(bluetooth::list(false, bluetooth)?, false)
        }
        Request::BluetoothConnect(device, connect) => {
            error = bluetooth.set(&device, connect).err();
            Data::Bluetooth(
                bluetooth::list(false, bluetooth).map_err(|e| error.unwrap_or(e))?,
                false,
            )
        }
        Request::Audio => Data::Audio(outputs()?),
        Request::AudioSelect(id) => {
            if !super::device::set_default_output(&id) {
                error = Some(Error::Unavailable);
            }
            Data::Audio(outputs()?)
        }
    };
    Ok(ResultData {
        data: Some(data),
        error,
    })
}

fn radio_status(kind: RadioType) -> Result<Option<bool>, Error> {
    let radios = Radio::GetRadiosAsync()?.join()?;
    let mut state = None;
    for radio in radios {
        if radio.Kind()? == kind.kind() {
            state = Some(state.unwrap_or(false) || radio.State()? == RadioState::On);
        }
    }
    Ok(state)
}

fn set_radio(kind: RadioType, enabled: bool) -> Result<(), Error> {
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Err(Error::Denied);
    }
    let mut found = false;
    let target = if enabled {
        RadioState::On
    } else {
        RadioState::Off
    };
    for radio in Radio::GetRadiosAsync()?.join()? {
        if radio.Kind()? == kind.kind() {
            found = true;
            set_radio_state(&radio, target)?;
        }
    }
    if found {
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}

fn set_radio_state(radio: &Radio, target: RadioState) -> Result<(), Error> {
    let previous = radio.State()?;
    if previous == target {
        return Ok(());
    }
    if previous == RadioState::Disabled {
        return Err(Error::Unavailable);
    }
    let (send, receive) = mpsc::channel();
    let token = radio.StateChanged(
        &TypedEventHandler::<Radio, windows::core::IInspectable>::new(move |radio, _| {
            if radio.as_ref().and_then(|r| r.State().ok()) == Some(target) {
                let _ = send.send(());
            }
            Ok(())
        }),
    )?;
    let transition = (|| {
        if radio.SetStateAsync(target)?.join()? != RadioAccessStatus::Allowed {
            return Err(Error::Denied);
        }
        if radio.State()? != target {
            receive
                .recv_timeout(Duration::from_secs(4))
                .map_err(|_| Error::TimedOut)?;
        }
        Ok(())
    })();
    let _ = radio.RemoveStateChanged(token);
    transition
}

fn outputs() -> Result<Vec<Output>, Error> {
    use super::device::{endpoint_id, read_friendly_name};
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let active = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .and_then(|endpoint| endpoint_id(&endpoint));
        let list = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        Ok((0..list.GetCount()?)
            .filter_map(|i| {
                let endpoint = list.Item(i).ok()?;
                let id = endpoint_id(&endpoint)?;
                let name = read_friendly_name(&endpoint).unwrap_or_default();
                let active = active.as_ref() == Some(&id);
                Some(Output { id, name, active })
            })
            .collect())
    }
}
