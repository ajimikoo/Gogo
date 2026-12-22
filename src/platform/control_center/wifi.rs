use super::{win32, Error, RadioType, Secret};
use std::{
    ffi::c_void,
    fmt::Write,
    ptr::{self, NonNull},
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::WiFi::{
            wlan_notification_acm_connection_attempt_fail as CONNECTION_FAILED,
            wlan_notification_acm_connection_complete as CONNECTION_COMPLETE,
            wlan_notification_acm_scan_complete as SCAN_COMPLETE,
            wlan_notification_acm_scan_fail as SCAN_FAILED, *,
        },
    },
};

#[derive(Clone)]
pub(crate) struct Network {
    pub name: String,
    pub connected: bool,
    pub saved: bool,
    pub security: Security,
    pub signal: u32,
    pub joinable: bool,
    interface: GUID,
    ssid: DOT11_SSID,
    profile: [u16; 256],
    cipher: DOT11_CIPHER_ALGORITHM,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    Open,
    Wpa,
    Wpa2,
    Wpa3,
    Other,
}

#[derive(Default)]
pub(crate) struct Wifi {
    pub radio: Option<bool>,
    pub connected: Option<(GUID, String)>,
    pub networks: Vec<Network>,
    pub has_list: bool,
}

struct Client(HANDLE);

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

struct WlanBuffer<T>(NonNull<T>);

impl<T> Drop for WlanBuffer<T> {
    fn drop(&mut self) {
        unsafe { WlanFreeMemory(self.0.as_ptr().cast()) };
    }
}

#[derive(Clone, Copy)]
struct Notification {
    interface: GUID,
    code: WLAN_NOTIFICATION_ACM,
    ssid: Option<DOT11_SSID>,
    reason: u32,
}

unsafe extern "system" fn receive(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    let Some(data) = (unsafe { data.as_ref() }) else {
        return;
    };
    let code = WLAN_NOTIFICATION_ACM(data.NotificationCode as i32);
    let mut notice = Notification {
        interface: data.InterfaceGuid,
        code,
        ssid: None,
        reason: 0,
    };
    if matches!(code, CONNECTION_COMPLETE | CONNECTION_FAILED)
        && data.dwDataSize as usize
            >= std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml)
        && !data.pData.is_null()
    {
        // Read only the bounded fields. The variable-size payload can end before strProfileXml.
        let pd = data.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
        notice.ssid = Some(unsafe { ptr::addr_of!((*pd).dot11Ssid).read() });
        notice.reason = unsafe { ptr::addr_of!((*pd).wlanReasonCode).read() };
    }
    let sender = unsafe { &*context.cast::<Sender<Notification>>() };
    let _ = sender.send(notice);
}

impl Client {
    fn new() -> Result<Self, Error> {
        let mut handle = HANDLE::default();
        let mut version = 0;
        win32(unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) })?;
        Ok(Self(handle))
    }

    fn interfaces(&self) -> Result<Vec<WLAN_INTERFACE_INFO>, Error> {
        let mut list = ptr::null_mut();
        win32(unsafe { WlanEnumInterfaces(self.0, None, &mut list) })?;
        let list = WlanBuffer(NonNull::new(list).ok_or(Error::Failed)?);
        unsafe {
            Ok(std::slice::from_raw_parts(
                ptr::addr_of!((*list.0.as_ptr()).InterfaceInfo).cast(),
                (*list.0.as_ptr()).dwNumberOfItems as usize,
            )
            .to_vec())
        }
    }

    fn wait_for(
        interface: GUID,
        timeout: Duration,
        send: impl FnOnce() -> u32,
        predicate: impl Fn(Notification) -> Option<Result<(), Error>>,
    ) -> Result<(), Error> {
        let (tx, rx) = mpsc::channel::<Notification>();
        // The registration waits for in-flight callbacks when removed. If Windows
        // rejects unregistering, closing the handle still precedes releasing context.
        let tx = Box::new(tx);
        let context = ptr::from_ref(tx.as_ref()).cast();
        let client = Client::new()?;
        unsafe {
            win32(WlanRegisterNotification(
                client.0,
                WLAN_NOTIFICATION_SOURCE_ACM,
                false,
                Some(receive),
                Some(context),
                None,
                None,
            ))?;
        }
        wlan_result(send())?;
        let deadline = Instant::now() + timeout;
        loop {
            let notice = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| Error::TimedOut)?;
            if notice.interface == interface {
                if let Some(result) = predicate(notice) {
                    return result;
                }
            }
        }
    }

    fn list(&self, interface: GUID) -> Result<Vec<Network>, Error> {
        let mut list = ptr::null_mut();
        wlan_result(unsafe {
            WlanGetAvailableNetworkList(self.0, &interface, 0, None, &mut list)
        })?;
        let list = WlanBuffer(NonNull::new(list).ok_or(Error::Failed)?);
        let mut networks: Vec<_> = unsafe {
            std::slice::from_raw_parts(
                ptr::addr_of!((*list.0.as_ptr()).Network).cast(),
                (*list.0.as_ptr()).dwNumberOfItems as usize,
            )
        }
        .iter()
        .filter(|n: &&WLAN_AVAILABLE_NETWORK| {
            n.dot11BssType == dot11_BSS_type_infrastructure && n.dot11Ssid.uSSIDLength > 0
        })
        .map(|row| {
            let saved =
                row.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && row.strProfileName[0] != 0;
            let security = match row.dot11DefaultAuthAlgorithm {
                DOT11_AUTH_ALGO_WPA_PSK => Security::Wpa,
                DOT11_AUTH_ALGO_RSNA_PSK => Security::Wpa2,
                DOT11_AUTH_ALGO_WPA3_SAE => Security::Wpa3,
                _ if !row.bSecurityEnabled.as_bool() => Security::Open,
                _ => Security::Other,
            };
            Network {
                name: ssid_text(&row.dot11Ssid),
                connected: row.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                saved,
                security,
                signal: row.wlanSignalQuality.min(100),
                joinable: row.bNetworkConnectable.as_bool()
                    && (saved || security != Security::Other),
                interface,
                ssid: row.dot11Ssid,
                profile: row.strProfileName,
                cipher: row.dot11DefaultCipherAlgorithm,
            }
        })
        .collect();
        networks.sort_by_key(|n| (!n.connected, !n.saved, std::cmp::Reverse(n.signal)));
        Ok(networks)
    }
}

fn ssid_bytes(ssid: &DOT11_SSID) -> &[u8] {
    &ssid.ucSSID[..(ssid.uSSIDLength as usize).min(ssid.ucSSID.len())]
}

fn ssid_text(ssid: &DOT11_SSID) -> String {
    String::from_utf8_lossy(ssid_bytes(ssid))
        .chars()
        .filter(|ch| {
            !ch.is_control() && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect()
}

fn wlan_result(code: u32) -> Result<(), Error> {
    if code == 5 {
        Err(Error::Location)
    } else {
        win32(code)
    }
}

pub(super) fn status(include_list: bool) -> Result<Wifi, Error> {
    let radio = super::radio_status(RadioType::Wifi).ok().flatten();
    let mut status = Wifi {
        radio,
        ..Wifi::default()
    };
    if radio == Some(false) {
        return Ok(status);
    }
    let client = Client::new()?;
    let interfaces = client.interfaces()?;
    let active = interfaces
        .iter()
        .find(|i| i.isState == wlan_interface_state_connected);
    if let Some(active) = active {
        let mut size = 0;
        let mut data = ptr::null_mut();
        // Reading the SSID is location-gated on current Windows. Defer that
        // request until the user enters the Wi-Fi page.
        let mut name = String::new();
        if include_list {
            let result = unsafe {
                WlanQueryInterface(
                    client.0,
                    &active.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    None,
                    &mut size,
                    &mut data,
                    None,
                )
            };
            if result == 0 {
                if let Some(data) = NonNull::new(data.cast::<WLAN_CONNECTION_ATTRIBUTES>()) {
                    let data = WlanBuffer(data);
                    if size as usize >= std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                        name = ssid_text(unsafe {
                            &data.0.as_ref().wlanAssociationAttributes.dot11Ssid
                        });
                    }
                }
            }
        }
        status.connected = Some((active.InterfaceGuid, name));
    }
    if include_list {
        let Some(interface) = active.or_else(|| interfaces.first()) else {
            return Err(Error::Unavailable);
        };
        status.networks = client.list(interface.InterfaceGuid)?;
        status.has_list = true;
    }
    if !interfaces.is_empty() && status.radio.is_none() {
        status.radio = Some(true);
    }
    Ok(status)
}

pub(super) fn scan() -> Result<Wifi, Error> {
    if super::radio_status(RadioType::Wifi)? == Some(false) {
        return status(false);
    }
    let client = Client::new()?;
    let interfaces = client.interfaces()?;
    let interface = interfaces
        .iter()
        .find(|i| i.isState == wlan_interface_state_connected)
        .or_else(|| interfaces.first())
        .ok_or(Error::Unavailable)?
        .InterfaceGuid;
    Client::wait_for(
        interface,
        Duration::from_secs(5),
        || unsafe { WlanScan(client.0, &interface, None, None, None) },
        |notice| match notice.code {
            SCAN_COMPLETE => Some(Ok(())),
            SCAN_FAILED => Some(Err(Error::Failed)),
            _ => None,
        },
    )?;
    status(true)
}

pub(super) fn disconnect(interface: GUID) -> Result<(), Error> {
    let client = Client::new()?;
    Client::wait_for(
        interface,
        Duration::from_secs(8),
        || unsafe { WlanDisconnect(client.0, &interface, None) },
        |notice| (notice.code == wlan_notification_acm_disconnected).then_some(Ok(())),
    )
}

pub(super) fn join(network: &Network, password: Secret) -> Result<(), Error> {
    if !network.joinable {
        return Err(Error::UnsupportedNetwork);
    }
    let mut profile = Secret(Vec::new());
    let mut ssid = network.ssid;
    let (mode, name) = if network.saved {
        (
            wlan_connection_mode_profile,
            PCWSTR(network.profile.as_ptr()),
        )
    } else if network.security == Security::Open {
        (wlan_connection_mode_discovery_unsecure, PCWSTR::null())
    } else {
        profile = temporary_profile(network, &password)?;
        (
            wlan_connection_mode_temporary_profile,
            PCWSTR(profile.0.as_ptr()),
        )
    };
    drop(password);
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: mode,
        strProfile: name,
        pDot11Ssid: &mut ssid,
        dot11BssType: dot11_BSS_type_infrastructure,
        ..Default::default()
    };
    let client = Client::new()?;
    let result = Client::wait_for(
        network.interface,
        Duration::from_secs(25),
        || unsafe { WlanConnect(client.0, &network.interface, &parameters, None) },
        |notice| {
            if ssid_bytes(&notice.ssid?) != ssid_bytes(&network.ssid) {
                return None;
            }
            match notice.code {
                CONNECTION_COMPLETE | CONNECTION_FAILED => Some(match notice.reason {
                    0 if notice.code == CONNECTION_COMPLETE => Ok(()),
                    WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED => Err(Error::InvalidPassword),
                    _ => Err(Error::Failed),
                }),
                _ => None,
            }
        },
    );
    drop(profile);
    result
}

fn temporary_profile(network: &Network, password: &Secret) -> Result<Secret, Error> {
    let units = &password.0;
    let ascii = |ch: &u16| (32..=126).contains(ch);
    let raw_psk = units.len() == 64
        && units
            .iter()
            .all(|ch| u8::try_from(*ch).is_ok_and(|ch| ch.is_ascii_hexdigit()))
        && network.security != Security::Wpa3;
    if !raw_psk && (!(8..=63).contains(&units.len()) || !units.iter().all(ascii)) {
        return Err(Error::InvalidPassword);
    }
    let auth = match network.security {
        Security::Wpa => "WPAPSK",
        Security::Wpa2 => "WPA2PSK",
        Security::Wpa3 => "WPA3SAE",
        _ => return Err(Error::UnsupportedNetwork),
    };
    let cipher = match network.cipher {
        DOT11_CIPHER_ALGO_TKIP => "TKIP",
        DOT11_CIPHER_ALGO_CCMP => "AES",
        _ => return Err(Error::UnsupportedNetwork),
    };
    let key_type = if raw_psk { "networkKey" } else { "passPhrase" };
    let mut hex = String::new();
    for byte in ssid_bytes(&network.ssid) {
        let _ = write!(hex, "{byte:02X}");
    }
    // The SSID is encoded as bytes, never interpolated as XML text. Build the
    // sensitive portion directly in the zeroing buffer and pass it to Windows.
    let prefix = format!("<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{hex}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>{key_type}</keyType><protected>false</protected><keyMaterial>");
    const SUFFIX: &str = "</keyMaterial></sharedKey></security></MSM></WLANProfile>";
    let mut xml = Secret(Vec::with_capacity(
        prefix.len() + units.len() * 5 + SUFFIX.len() + 1,
    ));
    xml.0.extend(prefix.encode_utf16());
    for &ch in units {
        match ch as u8 {
            b'&' => xml.0.extend("&amp;".encode_utf16()),
            b'<' => xml.0.extend("&lt;".encode_utf16()),
            b'>' => xml.0.extend("&gt;".encode_utf16()),
            _ => xml.0.push(ch),
        }
    }
    xml.0.extend(SUFFIX.encode_utf16());
    xml.0.push(0);
    Ok(xml)
}

#[cfg(test)]
impl Network {
    pub(crate) fn fixture(name: &str, security: Security, saved: bool) -> Self {
        let mut bytes = [0; 32];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Self {
            name: name.into(),
            connected: false,
            saved,
            security,
            signal: 87,
            joinable: true,
            interface: GUID::zeroed(),
            ssid: DOT11_SSID {
                uSSIDLength: name.len() as u32,
                ucSSID: bytes,
            },
            profile: [0; 256],
            cipher: DOT11_CIPHER_ALGO_CCMP,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_profile_keeps_the_ssid_byte_exact_and_escapes_key_material() {
        let network = Network::fixture("A<&", Security::Wpa2, false);
        let mut password = Secret::default();
        for unit in "test<&>pass".encode_utf16() {
            password.push(unit);
        }
        let xml = temporary_profile(&network, &password).unwrap();
        let test_xml = String::from_utf16_lossy(&xml.0);
        assert!(test_xml.contains("<hex>413C26</hex>"));
        assert!(test_xml.contains("<keyMaterial>test&lt;&amp;&gt;pass</keyMaterial>"));
        assert_eq!(xml.0.last(), Some(&0));
        assert!(matches!(
            temporary_profile(&network, &Secret::default()),
            Err(Error::InvalidPassword)
        ));
    }
}
