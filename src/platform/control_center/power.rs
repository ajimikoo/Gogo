use super::{win32, Error};
use windows::{
    core::{s, w, GUID, PCSTR},
    Win32::{
        Foundation::{FreeLibrary, LocalFree, HLOCAL, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
            Power::{
                GetSystemPowerStatus, PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName,
                PowerSetActiveScheme, ACCESS_SCHEME, SYSTEM_POWER_STATUS,
            },
        },
    },
};

const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BALANCED: GUID = GUID::zeroed();
const PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);
const BALANCED_PLAN: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const SAVER_PLAN: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const PERFORMANCE_PLAN: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PowerChoice {
    Mode(GUID),
    Plan(GUID),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Strength {
    Efficiency,
    Balanced,
    Performance,
    SaverPlan,
    Custom,
}

pub(crate) struct Profile {
    pub choice: PowerChoice,
    pub strength: Strength,
    pub name: String,
}

#[derive(Default)]
pub(crate) struct Power {
    pub battery: Option<u8>,
    pub remaining_minutes: Option<u32>,
    pub charging: bool,
    pub saver: Option<bool>,
    pub active: Option<PowerChoice>,
    pub profiles: Vec<Profile>,
}

struct PowerApi(HMODULE);

impl Drop for PowerApi {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

impl PowerApi {
    fn new() -> Option<Self> {
        unsafe {
            LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                .ok()
                .map(Self)
        }
    }

    fn get_mode(&self, ac: bool) -> Option<GUID> {
        let name = if ac {
            s!("PowerGetUserConfiguredACPowerMode")
        } else {
            s!("PowerGetUserConfiguredDCPowerMode")
        };
        let proc = unsafe { GetProcAddress(self.0, name) }?;
        let get: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(proc) };
        let mut mode = GUID::zeroed();
        (unsafe { get(&mut mode) } == 0).then_some(mode)
    }

    fn set_mode(&self, ac: bool, mode: GUID) -> Result<(), Error> {
        let name: PCSTR = if ac {
            s!("PowerSetUserConfiguredACPowerMode")
        } else {
            s!("PowerSetUserConfiguredDCPowerMode")
        };
        let proc = unsafe { GetProcAddress(self.0, name) }.ok_or(Error::Unavailable)?;
        let set: unsafe extern "system" fn(*const GUID) -> u32 =
            unsafe { std::mem::transmute(proc) };
        win32(unsafe { set(&mode) })
    }
}

fn status() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    Some(status)
}

fn active_plan() -> Option<GUID> {
    let mut plan = std::ptr::null_mut();
    unsafe {
        if PowerGetActiveScheme(None, &mut plan).0 != 0 || plan.is_null() {
            return None;
        }
        let id = *plan;
        let _ = LocalFree(Some(HLOCAL(plan.cast())));
        Some(id)
    }
}

fn plan_name(id: GUID) -> String {
    let mut size = 0;
    unsafe {
        let _ = PowerReadFriendlyName(None, Some(&id), None, None, None, &mut size);
        if size == 0 {
            return String::new();
        }
        let mut name = vec![0u16; size.div_ceil(2) as usize];
        if PowerReadFriendlyName(
            None,
            Some(&id),
            None,
            None,
            Some(name.as_mut_ptr().cast()),
            &mut size,
        )
        .0 != 0
        {
            return String::new();
        }
        String::from_utf16_lossy(name.split(|v| *v == 0).next().unwrap_or_default())
    }
}

pub(super) fn read() -> Power {
    let mut result = Power::default();
    let mut ac = true;
    if let Some(status) = status() {
        ac = status.ACLineStatus == 1;
        if status.BatteryFlag != 255 && status.BatteryFlag & 128 == 0 {
            result.battery =
                (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
            result.charging = status.BatteryFlag & 8 != 0;
            result.remaining_minutes =
                (!ac && status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime / 60);
        }
        result.saver = Some(status.SystemStatusFlag != 0);
    }
    let plan = active_plan();
    // Power modes apply when Windows is using its Balanced scheme. Other
    // schemes are listed as plans and activated by PowerSetActiveScheme.
    let mode = (plan == Some(BALANCED_PLAN))
        .then(|| PowerApi::new()?.get_mode(ac))
        .flatten();
    result.active = mode
        .filter(|id| [EFFICIENCY, BALANCED, PERFORMANCE].contains(id))
        .map(PowerChoice::Mode)
        .or_else(|| plan.map(PowerChoice::Plan));
    if mode.is_some() {
        result.profiles.extend(
            [
                (EFFICIENCY, Strength::Efficiency),
                (BALANCED, Strength::Balanced),
                (PERFORMANCE, Strength::Performance),
            ]
            .map(|(id, strength)| Profile {
                choice: PowerChoice::Mode(id),
                strength,
                name: String::new(),
            }),
        );
    }
    for index in 0.. {
        let mut id = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        if unsafe {
            PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(std::ptr::from_mut(&mut id).cast()),
                &mut size,
            )
        }
        .0 != 0
        {
            break;
        }
        if mode.is_some() && id == BALANCED_PLAN {
            continue;
        }
        let strength = match id {
            BALANCED_PLAN => Strength::Balanced,
            PERFORMANCE_PLAN => Strength::Performance,
            SAVER_PLAN => Strength::SaverPlan,
            _ => Strength::Custom,
        };
        result.profiles.push(Profile {
            choice: PowerChoice::Plan(id),
            strength,
            name: plan_name(id),
        });
    }
    result
}

pub(super) fn select(choice: PowerChoice) -> Result<(), Error> {
    match choice {
        PowerChoice::Plan(plan) => win32(unsafe { PowerSetActiveScheme(None, Some(&plan)) }.0),
        PowerChoice::Mode(mode) => {
            let ac = status().ok_or(Error::Unavailable)?.ACLineStatus == 1;
            PowerApi::new()
                .ok_or(Error::Unavailable)?
                .set_mode(ac, mode)
        }
    }
}
