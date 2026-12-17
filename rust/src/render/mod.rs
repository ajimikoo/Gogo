mod native;
pub use crate::ui::overlay::RenderedOutcome;
use crate::ui::{
    overlay::{OverlayHost, RenderStepTiming},
    UiState,
};
pub(crate) use native::capture::pump_capture;
use windows::Win32::Foundation::HWND;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Selection {
    Slint,
    Native,
    Auto,
}
pub fn comparison_file() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("renderer.txt"))
        .filter(|p| p.is_file())
}
impl Selection {
    pub fn parse(args: &[std::ffi::OsString]) -> Result<Self, String> {
        let config;
        let name = match args.iter().position(|a| a == "--renderer") {
            Some(i) => args.get(i + 1).and_then(|v| v.to_str()),
            None => {
                config = comparison_file()
                    .map(std::fs::read_to_string)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                Some(config.as_deref().unwrap_or("slint").trim())
            }
        };
        match name {
            Some("slint") => Ok(Self::Slint),
            Some("native") => Ok(Self::Native),
            Some("auto") => Ok(Self::Auto),
            _ => Err("Expected --renderer slint, native or auto".into()),
        }
    }
    fn choose<T>(
        self,
        native: impl FnOnce() -> Result<T, String>,
        software: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        match self {
            Self::Slint => software(),
            Self::Native => native(),
            Self::Auto => native().or_else(|e| {
                eprintln!("Native renderer unavailable: {e}");
                software()
            }),
        }
    }
}
pub enum Backend {
    Software(Box<OverlayHost>),
    Native(Box<native::Host>),
}
impl Backend {
    pub fn new(selection: Selection) -> Result<Self, String> {
        selection.choose(
            || {
                native::Host::new()
                    .map(|h| Self::Native(Box::new(h)))
                    .map_err(|e| format!("Native initialization: {e}"))
            },
            || OverlayHost::new().map(|h| Self::Software(Box::new(h))),
        )
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::Software(_) => "slint",
            Self::Native(_) => "native",
        }
    }
    pub fn retarget(
        &mut self,
        motion: &crate::core::motion::ShellMotionModel,
        t: u64,
        canvas: f32,
    ) {
        if let Self::Native(host) = self {
            if let Err(e) = host.animate(motion, t, canvas) {
                eprintln!("Native shell keyframes unavailable: {e}");
                host.finish_motion();
            }
        }
    }
    pub fn settle(&mut self) {
        if let Self::Native(host) = self {
            host.finish_motion();
        }
    }
    pub fn render_now(&mut self) -> bool {
        self.render_now_timed().presented
    }
    pub fn hwnd(&self) -> HWND {
        match self {
            Self::Software(b) => b.hwnd(),
            Self::Native(b) => b.hwnd(),
        }
    }
    pub fn set_canvas(&mut self, w: f32, h: f32, dpi: f32) -> Result<(), String> {
        match self {
            Self::Software(b) => b.set_canvas(w, h, dpi),
            Self::Native(b) => b.set_canvas(w, h, dpi),
        }
    }
    pub fn set_position_px(&mut self, x: i32, y: i32) {
        match self {
            Self::Software(b) => b.set_position_px(x, y),
            Self::Native(b) => b.set_position_px(x, y),
        }
    }
    pub fn can_fast_morph(&self) -> bool {
        match self {
            Self::Software(b) => b.can_fast_morph(),
            Self::Native(b) => b.can_fast_morph(),
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn apply_morph_geometry(
        &mut self,
        v: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        s: f32,
        g: f32,
    ) {
        match self {
            Self::Software(b) => {
                b.apply_morph_geometry(v, x, y, w, h, r, s, g);
            }
            Self::Native(b) => b.apply_morph_geometry(v, x, y, w, h, r, s, g),
        }
    }
    pub fn apply(&mut self, ui: &UiState) {
        match self {
            Self::Software(b) => b.apply(ui),
            Self::Native(b) => b.apply(ui),
        }
    }
    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        match self {
            Self::Software(b) => b.render_now_timed(),
            Self::Native(b) => b.render_now_timed(),
        }
    }
    pub fn show_overlay(&mut self) {
        match self {
            Self::Software(b) => b.show_overlay(),
            Self::Native(b) => b.show_overlay(),
        }
    }
    pub fn hide_overlay(&mut self) {
        match self {
            Self::Software(b) => b.hide_overlay(),
            Self::Native(b) => b.hide_overlay(),
        }
    }
    pub fn set_click_through_all(&mut self, enabled: bool) {
        match self {
            Self::Software(b) => b.set_click_through_all(enabled),
            Self::Native(b) => b.set_click_through_all(enabled),
        }
    }
    pub fn is_shown(&self) -> bool {
        match self {
            Self::Software(b) => b.is_shown(),
            Self::Native(b) => b.is_shown(),
        }
    }
    pub fn copy_bgra_pixels(&self) -> (i32, i32, Vec<u8>) {
        match self {
            Self::Software(b) => b.copy_bgra_pixels(),
            Self::Native(b) => b.copy_bgra_pixels(),
        }
    }
    pub fn last_rendered_outcome(&self) -> Option<RenderedOutcome> {
        match self {
            Self::Software(b) => b.last_rendered_outcome(),
            Self::Native(b) => b.last_rendered_outcome(),
        }
    }
    pub fn next_recovery_delay_ms(&self) -> Option<u64> {
        match self {
            Self::Software(_) => None,
            Self::Native(b) => b.next_recovery_delay_ms(),
        }
    }
    pub fn flush_profile(&self) {
        if let Self::Native(b) = self {
            b.flush_profile();
        }
    }
}
#[test]
fn explicit_native_never_falls_back() {
    assert_eq!(
        Selection::parse(&["--renderer".into(), "native".into()]),
        Ok(Selection::Native)
    );
    assert!(Selection::Native
        .choose(|| Err("device".into()), || Ok(1))
        .is_err());
    assert_eq!(
        Selection::Auto.choose(|| Err("device".into()), || Ok(1)),
        Ok(1)
    );
}
