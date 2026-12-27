//! Windows theme-aware palette (Dark & Light) following `AppsUseLightTheme`.

/// Blend `fg` over `bg` in sRGB with opacity `alpha` in `[0.0, 1.0]`.
pub(super) fn blend_rgb(bg: u32, fg: u32, alpha: f32) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let mix = |shift: u32| -> u32 {
        let cb = ((bg >> shift) & 0xff) as f32;
        let cf = ((fg >> shift) & 0xff) as f32;
        (cb + (cf - cb) * a).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// Pack `0xRRGGBB` into Win32 GDI `COLORREF` (`0x00BBGGRR`).
pub(super) fn rgb_to_colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SettingsPalette {
    pub(super) is_light: bool,
    pub(super) canvas: u32,
    pub(super) sidebar: u32,
    pub(super) card: u32,
    pub(super) input: u32,
    pub(super) toggle_off: u32,
    pub(super) accent: u32,
    pub(super) accent_hover: u32,
    pub(super) accent_down: u32,
    pub(super) link_text: u32,
    pub(super) text_strong: u32,
    pub(super) text_primary: u32,
    pub(super) text_section: u32,
    pub(super) text_secondary: u32,
    pub(super) text_muted: u32,
    pub(super) text_ver: u32,
    pub(super) text_disabled: u32,
    pub(super) green: u32,
    pub(super) amber: u32,
    pub(super) danger: u32,
    pub(super) hairline_rgb: u32,
    pub(super) hairline_alpha: f32,
    pub(super) divider_rgb: u32,
    pub(super) divider_alpha: f32,
    pub(super) nav_active_rgb: u32,
    pub(super) nav_active_alpha: f32,
    pub(super) nav_hover_alpha: f32,
    pub(super) seg_track_rgb: u32,
    pub(super) seg_track_alpha: f32,
    pub(super) seg_thumb_rgb: u32,
    pub(super) seg_thumb_alpha: f32,
    pub(super) btn_neutral_rgb: u32,
    pub(super) btn_neutral_alpha: f32,
    pub(super) btn_neutral_hover_alpha: f32,
    pub(super) btn_neutral_down_alpha: f32,
    pub(super) scrollbar_rgb: u32,
    pub(super) scrollbar_alpha: f32,
}

impl SettingsPalette {
    pub(super) const DARK: Self = Self {
        is_light: false,
        canvas: 0x1E1E20,
        sidebar: 0x171719,
        card: 0x28282B,
        input: 0x1B1B1D,
        toggle_off: 0x3A3A3C,
        accent: 0x0A84FF,
        accent_hover: 0x2693FF,
        accent_down: 0x006CE0,
        link_text: 0x409CFF,
        text_strong: 0xFFFFFF,
        text_primary: 0xF5F5F7,
        text_section: 0xD1D1D6,
        text_secondary: 0x8E8E93,
        text_muted: 0xAEAEB2,
        text_ver: 0x8E8E93,
        text_disabled: 0x636366,
        green: 0x30D158,
        amber: 0xFFBC70,
        danger: 0xFF6961,
        hairline_rgb: 0xFFFFFF,
        hairline_alpha: 0.059, // #FFFFFF0F
        divider_rgb: 0xFFFFFF,
        divider_alpha: 0.047, // #FFFFFF0C
        nav_active_rgb: 0xFFFFFF,
        nav_active_alpha: 0.094, // #FFFFFF18
        nav_hover_alpha: 0.055,
        seg_track_rgb: 0xFFFFFF,
        seg_track_alpha: 0.078, // #FFFFFF14
        seg_thumb_rgb: 0xFFFFFF,
        seg_thumb_alpha: 0.169, // #FFFFFF2B
        btn_neutral_rgb: 0xFFFFFF,
        btn_neutral_alpha: 0.086, // #FFFFFF16
        btn_neutral_hover_alpha: 0.14,
        btn_neutral_down_alpha: 0.19,
        scrollbar_rgb: 0xFFFFFF,
        scrollbar_alpha: 0.24,
    };

    pub(super) const LIGHT: Self = Self {
        is_light: true,
        canvas: 0xF5F5F7,
        sidebar: 0xEBEBEF,
        card: 0xFFFFFF,
        input: 0xF0F0F3,
        toggle_off: 0xD1D1D6,
        accent: 0x007AFF,
        accent_hover: 0x0066D6,
        accent_down: 0x0055B3,
        link_text: 0x0066D6,
        text_strong: 0x1D1D1F,
        text_primary: 0x1D1D1F,
        text_section: 0x3A3A3C,
        text_secondary: 0x6E6E73,
        text_muted: 0x6E6E73,
        text_ver: 0x6E6E73,
        text_disabled: 0x98989D,
        green: 0x30D158,
        amber: 0xC93400,
        danger: 0xD70015,
        hairline_rgb: 0x000000,
        hairline_alpha: 0.071, // #00000012
        divider_rgb: 0x000000,
        divider_alpha: 0.063, // #00000010
        nav_active_rgb: 0x000000,
        nav_active_alpha: 0.059, // #0000000F
        nav_hover_alpha: 0.035,
        seg_track_rgb: 0x000000,
        seg_track_alpha: 0.051, // #0000000D
        seg_thumb_rgb: 0xFFFFFF,
        seg_thumb_alpha: 1.0, // #FFFFFF
        btn_neutral_rgb: 0x000000,
        btn_neutral_alpha: 0.063, // #00000010
        btn_neutral_hover_alpha: 0.10,
        btn_neutral_down_alpha: 0.14,
        scrollbar_rgb: 0x000000,
        scrollbar_alpha: 0.20,
    };

    pub(super) const fn for_light(light: bool) -> &'static Self {
        if light {
            &Self::LIGHT
        } else {
            &Self::DARK
        }
    }

    pub(super) fn seg_track_solid(&self) -> u32 {
        blend_rgb(self.card, self.seg_track_rgb, self.seg_track_alpha)
    }

    pub(super) fn seg_thumb_solid(&self) -> u32 {
        blend_rgb(
            self.seg_track_solid(),
            self.seg_thumb_rgb,
            self.seg_thumb_alpha,
        )
    }

    pub(super) fn nav_active_solid(&self) -> u32 {
        blend_rgb(self.sidebar, self.nav_active_rgb, self.nav_active_alpha)
    }

    pub(super) fn nav_hover_solid(&self) -> u32 {
        blend_rgb(self.sidebar, self.nav_active_rgb, self.nav_hover_alpha)
    }

    pub(super) fn btn_neutral_solid(&self) -> u32 {
        blend_rgb(self.card, self.btn_neutral_rgb, self.btn_neutral_alpha)
    }

    pub(super) fn btn_neutral_hover_solid(&self) -> u32 {
        blend_rgb(
            self.card,
            self.btn_neutral_rgb,
            self.btn_neutral_hover_alpha,
        )
    }

    pub(super) fn btn_neutral_down_solid(&self) -> u32 {
        blend_rgb(self.card, self.btn_neutral_rgb, self.btn_neutral_down_alpha)
    }
}

/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`.
/// Returns `true` for Light mode, `false` for Dark mode (default when missing/unreadable).
pub(super) fn detect_windows_light_theme() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut val: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut kind),
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && kind == REG_DWORD && val != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_settings_v2_spec_tokens() {
        let dark = SettingsPalette::for_light(false);
        assert_eq!(dark.canvas, 0x1E1E20);
        assert_eq!(dark.sidebar, 0x171719);
        assert_eq!(dark.card, 0x28282B);
        assert_eq!(dark.input, 0x1B1B1D);
        assert_eq!(dark.toggle_off, 0x3A3A3C);
        assert_eq!(dark.accent, 0x0A84FF);
        assert_eq!(dark.text_primary, 0xF5F5F7);
        assert_eq!(dark.text_secondary, 0x8E8E93);

        let light = SettingsPalette::for_light(true);
        assert_eq!(light.canvas, 0xF5F5F7);
        assert_eq!(light.sidebar, 0xEBEBEF);
        assert_eq!(light.card, 0xFFFFFF);
        assert_eq!(light.input, 0xF0F0F3);
        assert_eq!(light.toggle_off, 0xD1D1D6);
        assert_eq!(light.accent, 0x007AFF);
        assert_eq!(light.text_primary, 0x1D1D1F);
        assert_eq!(light.text_section, 0x3A3A3C);
        assert_eq!(light.text_secondary, 0x6E6E73);
    }

    #[test]
    fn dark_mode_text_and_link_tokens_pass_wcag_aa() {
        fn rel_luminance(rgb: u32) -> f64 {
            let chan = |shift: u32| {
                let s = ((rgb >> shift) & 0xff) as f64 / 255.0;
                if s <= 0.03928 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * chan(16) + 0.7152 * chan(8) + 0.0722 * chan(0)
        }
        fn contrast(fg: u32, bg: u32) -> f64 {
            let (l1, l2) = (rel_luminance(fg), rel_luminance(bg));
            let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
            (hi + 0.05) / (lo + 0.05)
        }

        let dark = SettingsPalette::for_light(false);
        assert_eq!(dark.text_ver, 0x8E8E93);
        assert_eq!(dark.text_muted, 0xAEAEB2);
        assert_eq!(dark.link_text, 0x409CFF);
        assert!(contrast(dark.text_ver, dark.sidebar) >= 4.5);
        assert!(contrast(dark.text_muted, dark.card) >= 4.5);
        assert!(contrast(dark.text_muted, dark.seg_track_solid()) >= 4.5);
        assert!(contrast(dark.link_text, dark.card) >= 4.5);

        let light = SettingsPalette::for_light(true);
        assert_eq!(light.link_text, 0x0066D6);
        assert!(contrast(light.link_text, light.card) >= 4.5);
    }

    #[test]
    fn colorref_and_blend_helpers_work_accurately() {
        assert_eq!(rgb_to_colorref(0x1E1E20), 0x0020_1E1E);
        assert_eq!(rgb_to_colorref(0x0A84FF), 0x00FF_840A);
        assert_eq!(blend_rgb(0x000000, 0xFFFFFF, 0.0), 0x000000);
        assert_eq!(blend_rgb(0x000000, 0xFFFFFF, 1.0), 0xFFFFFF);
        assert_eq!(blend_rgb(0x28282B, 0xFFFFFF, 0.047), 0x323235);
    }
}
