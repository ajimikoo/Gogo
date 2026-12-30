//! Real GPU-backed frosted backdrop blur (`HostBackdropBrush` + D2D GaussianBlur).
//!
//! Uses a minimal `#[repr(C)]` COM implementation of `IGraphicsEffect`,
//! `IGraphicsEffectSource`, and `IGraphicsEffectD2D1Interop` directly via
//! `windows::core` vtable builders so no extra `windows-core` direct dependency
//! (and no `Cargo.lock` change) is needed.

use crate::core::model::SurfaceSkin;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use windows::{
    core::{
        AgileReference, ComObject, ComObjectInner, Error, IInspectable, IUnknown, IUnknownImpl,
        Interface, Result, GUID, HRESULT, HSTRING, PCWSTR,
    },
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
        IGraphicsEffectSource_Vtbl, IGraphicsEffect_Impl, IGraphicsEffect_Vtbl,
    },
    Win32::{
        Foundation::{ERROR_SUCCESS, E_INVALIDARG, E_NOINTERFACE, E_POINTER},
        Graphics::Direct2D::{
            CLSID_D2D1GaussianBlur, Common::D2D1_BORDER_MODE_HARD,
            D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
            D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
        },
        System::{
            Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
            WinRT::Graphics::Direct2D::{
                IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
                IGraphicsEffectD2D1Interop_Vtbl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
                GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            },
        },
    },
    UI::Composition::{CompositionEffectBrush, CompositionEffectSourceParameter, Compositor},
};

const PERSONALIZE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ENABLE_TRANSPARENCY_VALUE: &str = "EnableTransparency";

const TRANSPARENCY_UNSET: u8 = u8::MAX;
static TRANSPARENCY_CACHE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(TRANSPARENCY_UNSET);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BackdropParams {
    pub sigma: f32,
    pub tint_alpha: u8,
}

/// Resolves GPU backdrop blur parameters for the active skin and OS transparency toggle.
pub(super) fn backdrop_blur_params(
    skin: SurfaceSkin,
    transparency_enabled: bool,
) -> Option<BackdropParams> {
    if !transparency_enabled || !skin.is_frosted() {
        return None;
    }
    let m = skin.material();
    Some(BackdropParams {
        sigma: m.blur_sigma,
        tint_alpha: m.alpha,
    })
}

/// Reads `HKCU\...\Themes\Personalize\EnableTransparency` (`REG_DWORD`) with
/// process-wide caching invalidated on `WM_SETTINGCHANGE | WM_SYSCOLORCHANGE`.
/// Defaults to `true` when the key or value is absent or unreadable.
pub(super) fn is_windows_transparency_enabled() -> bool {
    let cached = TRANSPARENCY_CACHE.load(Ordering::Relaxed);
    if cached != TRANSPARENCY_UNSET {
        return cached != 0;
    }
    let enabled = read_windows_transparency_enabled();
    TRANSPARENCY_CACHE.store(u8::from(enabled), Ordering::Relaxed);
    enabled
}

/// Clears the cached OS transparency preference so the next render refreshes it.
pub(super) fn invalidate_transparency_cache() {
    TRANSPARENCY_CACHE.store(TRANSPARENCY_UNSET, Ordering::Relaxed);
}

fn read_windows_transparency_enabled() -> bool {
    let subkey = HSTRING::from(PERSONALIZE_SUBKEY);
    let value_name = HSTRING::from(ENABLE_TRANSPARENCY_VALUE);
    let mut data: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `data` and `size` are valid writable stack locations sized for a `u32` DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &subkey,
            &value_name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast::<c_void>()),
            Some(&mut size),
        )
    };
    if status == ERROR_SUCCESS {
        data != 0
    } else {
        true
    }
}

#[repr(C)]
struct GaussianBlurEffect {
    vtbl_effect: &'static IGraphicsEffect_Vtbl,
    vtbl_source: &'static IGraphicsEffectSource_Vtbl,
    vtbl_interop: &'static IGraphicsEffectD2D1Interop_Vtbl,
    refs: AtomicU32,
    sigma: f32,
    source: AgileReference<IGraphicsEffectSource>,
    name: Mutex<HSTRING>,
}

const VTABLE_EFFECT: IGraphicsEffect_Vtbl = IGraphicsEffect_Vtbl::new::<GaussianBlurEffect, 0>();
const VTABLE_SOURCE: IGraphicsEffectSource_Vtbl =
    IGraphicsEffectSource_Vtbl::new::<GaussianBlurEffect, -1>();
const VTABLE_INTEROP: IGraphicsEffectD2D1Interop_Vtbl =
    IGraphicsEffectD2D1Interop_Vtbl::new::<GaussianBlurEffect, -2>();

impl GaussianBlurEffect {
    fn new(sigma: f32) -> Result<Self> {
        let raw_source: IGraphicsEffectSource =
            CompositionEffectSourceParameter::Create(&HSTRING::from("Backdrop"))?.cast()?;
        let source = AgileReference::new(&raw_source)?;
        Ok(Self {
            vtbl_effect: &VTABLE_EFFECT,
            vtbl_source: &VTABLE_SOURCE,
            vtbl_interop: &VTABLE_INTEROP,
            refs: AtomicU32::new(1),
            sigma,
            source,
            name: Mutex::new(HSTRING::new()),
        })
    }

    fn into_effect(self) -> IGraphicsEffect {
        let ptr = Box::into_raw(Box::new(self)).cast::<c_void>();
        // SAFETY: `vtbl_effect` sits at offset 0 and `refs` starts at 1,
        // transferring that single owned COM reference to `IGraphicsEffect`.
        unsafe { IGraphicsEffect::from_raw(ptr) }
    }
}

impl ComObjectInner for GaussianBlurEffect {
    type Outer = Self;

    fn into_object(self) -> ComObject<Self> {
        let ptr = NonNull::from(Box::leak(Box::new(self)));
        // SAFETY: `ptr` points to a heap-allocated `GaussianBlurEffect` with `refs == 1`.
        unsafe { ComObject::from_raw(ptr) }
    }
}

impl IUnknownImpl for GaussianBlurEffect {
    type Impl = Self;
    type Identity = IGraphicsEffect;

    fn get_impl(&self) -> &Self::Impl {
        self
    }

    fn get_impl_mut(&mut self) -> &mut Self::Impl {
        self
    }

    fn into_inner(self) -> Self::Impl {
        self
    }

    unsafe fn QueryInterface(&self, iid: *const GUID, interface: *mut *mut c_void) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return E_POINTER;
        }
        // SAFETY: `iid` and `interface` were verified non-null above.
        unsafe {
            let target = *iid;
            let ptr = if target == IUnknown::IID
                || target == IInspectable::IID
                || target == IGraphicsEffect::IID
            {
                &self.vtbl_effect as *const _ as *mut c_void
            } else if target == IGraphicsEffectSource::IID {
                &self.vtbl_source as *const _ as *mut c_void
            } else if target == IGraphicsEffectD2D1Interop::IID {
                &self.vtbl_interop as *const _ as *mut c_void
            } else {
                *interface = std::ptr::null_mut();
                return E_NOINTERFACE;
            };
            self.AddRef();
            *interface = ptr;
            HRESULT(0)
        }
    }

    fn AddRef(&self) -> u32 {
        self.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe fn Release(self_: *mut Self) -> u32 {
        // SAFETY: `self_` was allocated via `Box::into_raw` and remains valid until refs hit 0.
        unsafe {
            let prev = (*self_).refs.fetch_sub(1, Ordering::Release);
            if prev == 1 {
                std::sync::atomic::fence(Ordering::Acquire);
                drop(Box::from_raw(self_));
            }
            prev - 1
        }
    }

    fn is_reference_count_one(&self) -> bool {
        self.refs.load(Ordering::Acquire) == 1
    }

    unsafe fn GetTrustLevel(&self, value: *mut i32) -> HRESULT {
        if value.is_null() {
            return E_POINTER;
        }
        // SAFETY: `value` was verified non-null above. BaseTrust == 0.
        unsafe {
            *value = 0;
        }
        HRESULT(0)
    }

    fn to_object(&self) -> ComObject<Self::Impl> {
        self.AddRef();
        // SAFETY: `self` lives inside a heap allocation managed by `refs`;
        // `AddRef` above accounts for the new `ComObject` handle.
        unsafe { ComObject::from_raw(NonNull::from(self)) }
    }
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect {}

impl IGraphicsEffect_Impl for GaussianBlurEffect {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if name.is_null() || index.is_null() || mapping.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        // SAFETY: `name` is a non-null NUL-terminated UTF-16 string provided by Composition.
        let key = unsafe { name.to_string() }.map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        let (prop_index, prop_mapping) = match key.as_str() {
            "BlurAmount" => (
                D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            ),
            "Optimization" => (
                D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
                GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            ),
            "BorderMode" => (
                D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            ),
            _ => return Err(Error::from_hresult(E_INVALIDARG)),
        };
        // SAFETY: `index` and `mapping` were verified non-null above.
        unsafe {
            *index = prop_index;
            *mapping = prop_mapping;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.sigma)?.cast(),
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast(),
            2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast(),
            _ => Err(Error::from_hresult(E_INVALIDARG)),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        match index {
            0 => self.source.resolve(),
            _ => Err(Error::from_hresult(E_INVALIDARG)),
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Builds a compositor-native Gaussian blur brush sampling the desktop behind the window.
pub(super) fn create_backdrop_blur_brush(
    c: &Compositor,
    sigma: f32,
) -> Result<CompositionEffectBrush> {
    let effect = GaussianBlurEffect::new(sigma)?.into_effect();
    let brush = c.CreateEffectFactory(&effect)?.CreateBrush()?;
    let host = c.CreateHostBackdropBrush()?;
    brush.SetSourceParameter(&HSTRING::from("Backdrop"), &host)?;
    Ok(brush)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_blur_params_covers_all_skins_and_transparency() {
        assert_eq!(
            backdrop_blur_params(SurfaceSkin::FrostedGlass, true),
            Some(BackdropParams {
                sigma: 22.0,
                tint_alpha: 0xA3,
            })
        );
        assert_eq!(
            backdrop_blur_params(SurfaceSkin::FrostLight, true),
            Some(BackdropParams {
                sigma: 20.0,
                tint_alpha: 0x99,
            })
        );
        assert_eq!(backdrop_blur_params(SurfaceSkin::AppleOled, true), None);
        assert_eq!(backdrop_blur_params(SurfaceSkin::WarmPaper, true), None);

        for skin in [
            SurfaceSkin::AppleOled,
            SurfaceSkin::WarmPaper,
            SurfaceSkin::FrostedGlass,
            SurfaceSkin::FrostLight,
        ] {
            assert_eq!(backdrop_blur_params(skin, false), None);
        }
    }

    #[test]
    fn is_windows_transparency_enabled_does_not_panic() {
        invalidate_transparency_cache();
        let first = is_windows_transparency_enabled();
        let second = is_windows_transparency_enabled();
        assert_eq!(first, second);
    }

    #[test]
    #[ignore = "requires interactive Windows composition and D3D hardware"]
    fn backdrop_blur_brush_and_skins_render_without_crash() {
        use crate::core::model::SurfaceSkin;
        use crate::render::compositor::Host;
        use crate::ui::{view_model::visual_state, UiState};

        let mut host = Host::new().expect("Host::new");
        host.set_canvas(540.0, 282.0, 1.0).expect("set_canvas");
        let transparency = is_windows_transparency_enabled();

        let _ = create_backdrop_blur_brush(&host.c, 18.0).expect("create_backdrop_blur_brush");
        let _ =
            create_backdrop_blur_brush(&host.c, 16.0).expect("create_backdrop_blur_brush light");

        let read_backdrop_active = |h: &Host| -> f32 {
            let mut val = -1.0f32;
            let _ = h
                .shell
                .props
                .TryGetScalar(&HSTRING::from("BackdropActive"), &mut val)
                .expect("TryGetScalar");
            val
        };

        let mut ui = UiState {
            visible: true,
            visual_state: visual_state::COMPACT_MUSIC,
            has_media: true,
            playing: true,
            canvas_w: 540.0,
            canvas_h: 282.0,
            body_x: 175.0,
            body_y: 0.0,
            body_w: 190.0,
            body_h: 36.0,
            corner_radius: 18.0,
            shoulder: 14.0,
            reduced_motion: true,
            ..Default::default()
        };
        ui.layout.ui_scale = 1.0;

        for skin in [SurfaceSkin::FrostedGlass, SurfaceSkin::FrostLight] {
            for shape in [0i32, 1i32] {
                ui.skin = skin;
                ui.shape = shape;
                ui.body_y = if shape == 0 { 0.0 } else { 8.0 };
                host.apply(&ui);
                let step = host.render_now_timed();
                assert!(
                    step.presented,
                    "skin={skin:?} shape={shape} did not present"
                );
                if transparency {
                    assert_eq!(
                        read_backdrop_active(&host),
                        1.0,
                        "expected active blur for skin={skin:?} shape={shape}"
                    );
                }
            }
        }

        // Entering SmartPeek clears backdrop; exiting restores it immediately.
        ui.skin = SurfaceSkin::FrostedGlass;
        ui.shape = 0;
        ui.body_y = 0.0;
        ui.visual_state = visual_state::SMART_PEEK;
        host.apply(&ui);
        assert!(host.render_now_timed().presented);
        assert_eq!(read_backdrop_active(&host), 0.0);

        ui.visual_state = visual_state::COMPACT_MUSIC;
        host.apply(&ui);
        assert!(host.render_now_timed().presented);
        if transparency {
            assert_eq!(read_backdrop_active(&host), 1.0);
        }

        // Opaque skins deactivate backdrop cleanly.
        for skin in [SurfaceSkin::AppleOled, SurfaceSkin::WarmPaper] {
            for shape in [0i32, 1i32] {
                ui.skin = skin;
                ui.shape = shape;
                host.apply(&ui);
                let _ = host.render_now_timed();
                assert_eq!(read_backdrop_active(&host), 0.0);
            }
        }

        assert_eq!(host.stats().rebuilds, 0);
    }
}
