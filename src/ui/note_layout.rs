use std::{cell::RefCell, ops::Range, sync::Arc};

use windows::{
    core::{w, Result},
    Win32::Graphics::DirectWrite::*,
};

const FONT_SIZE: f32 = 14.;
pub(crate) use crate::core::notes::NOTE_LINE_HEIGHT_DIP as LINE_HEIGHT;

thread_local! {
    static WRITE: Option<IDWriteFactory> = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok() };
    static MEASURED_NOTE: RefCell<Option<(Arc<str>, f32, f32)>> = const { RefCell::new(None) };
}

pub(crate) fn measured_height(text: &Arc<str>, width: f32) -> f32 {
    MEASURED_NOTE.with_borrow_mut(|cached| {
        if let Some((previous, previous_width, height)) = cached {
            if Arc::ptr_eq(previous, text) && *previous_width == width {
                return *height;
            }
        }
        let height = NoteLayout::open(text, width).map_or_else(
            || crate::core::notes::note_unwrapped_height(text),
            |layout| layout.height(),
        );
        *cached = Some((text.clone(), width, height));
        height
    })
}

#[derive(Clone, PartialEq)]
pub(crate) struct NoteText {
    pub text: Arc<str>,
    pub scroll: f32,
    pub caret: Option<usize>,
    pub selection: Range<usize>,
    pub width: f32,
    pub scale: f32,
}

pub(crate) struct NoteLayout<'a> {
    pub native: IDWriteTextLayout,
    text: &'a str,
}

impl<'a> NoteLayout<'a> {
    pub fn open(text: &'a str, width: f32) -> Option<Self> {
        WRITE.with(|write| Self::new(write.as_ref()?, text, width).ok())
    }

    pub fn new(write: &IDWriteFactory, text: &'a str, width: f32) -> Result<Self> {
        let mut wide: Vec<_> = text.encode_utf16().collect();
        if text.is_empty() || text.ends_with('\n') {
            wide.push(0x200b);
        }
        let native = unsafe {
            let format = write.CreateTextFormat(
                w!("Segoe UI Variable"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                FONT_SIZE,
                w!("en-us"),
            )?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, LINE_HEIGHT, 17.)?;
            write.CreateTextLayout(&wide, &format, width.max(1.), 2_000_000.)?
        };
        Ok(Self { native, text })
    }

    pub fn max_scroll(&self, viewport: f32) -> f32 {
        (self.height() - viewport).max(0.)
    }

    pub fn height(&self) -> f32 {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if unsafe { self.native.GetMetrics(&mut metrics) }.is_err() {
            return crate::core::notes::note_unwrapped_height(self.text);
        }
        metrics.height
    }

    fn byte_position(&self, wide: u32) -> usize {
        let mut remaining = wide as usize;
        for (byte, c) in self.text.char_indices() {
            if remaining < c.len_utf16() {
                return byte;
            }
            remaining -= c.len_utf16();
        }
        self.text.len()
    }

    fn wide_position(&self, byte: usize) -> u32 {
        self.text[..byte].encode_utf16().count() as u32
    }

    pub fn hit(&self, x: f32, y: f32) -> usize {
        let (mut trailing, mut inside, mut metrics) = Default::default();
        if unsafe {
            self.native
                .HitTestPoint(x, y, &mut trailing, &mut inside, &mut metrics)
        }
        .is_err()
        {
            return self.text.len();
        }
        self.byte_position(
            metrics.textPosition
                + if trailing.as_bool() {
                    metrics.length
                } else {
                    0
                },
        )
    }

    pub fn caret_point(&self, byte: usize) -> (f32, f32) {
        let (mut x, mut y, mut metrics) = Default::default();
        if unsafe {
            self.native.HitTestTextPosition(
                self.wide_position(byte),
                false,
                &mut x,
                &mut y,
                &mut metrics,
            )
        }
        .is_err()
            && byte > 0
        {
            let previous = self.text[..byte]
                .char_indices()
                .next_back()
                .map_or(0, |(pos, _)| pos);
            let _ = unsafe {
                self.native.HitTestTextPosition(
                    self.wide_position(previous),
                    true,
                    &mut x,
                    &mut y,
                    &mut metrics,
                )
            };
        }
        (x, y)
    }

    pub fn selection_rects(&self, range: Range<usize>) -> Vec<DWRITE_HIT_TEST_METRICS> {
        if range.is_empty() {
            return Vec::new();
        }
        let start = self.wide_position(range.start);
        let len = self.wide_position(range.end) - start;
        let mut count = 0;
        let _ = unsafe {
            self.native
                .HitTestTextRange(start, len, 0., 0., None, &mut count)
        };
        let mut rects = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
        if unsafe {
            self.native
                .HitTestTextRange(start, len, 0., 0., Some(&mut rects), &mut count)
        }
        .is_err()
        {
            rects.clear();
        }
        rects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_text_and_final_newline_have_hit_testable_carets() {
        let text = "🍵 Catatan panjang sekali\n";
        let layout = NoteLayout::open(text, 80.).unwrap();
        let (x, y) = layout.caret_point(text.len());
        assert_eq!(layout.hit(x, y + LINE_HEIGHT / 2.), text.len());
        assert!(y >= LINE_HEIGHT * 2.);
        assert!(layout.max_scroll(LINE_HEIGHT) >= LINE_HEIGHT * 2.);
        let (x, y) = layout.caret_point('🍵'.len_utf8());
        assert_eq!(layout.hit(x, y + LINE_HEIGHT / 2.), '🍵'.len_utf8());
    }

    #[test]
    fn notes_geometry_grows_with_wrapped_text_and_caps_the_viewport() {
        use crate::core::model::{AppState, PanelScale, PanelTab, VisualState};
        use crate::shell::geometry::{compute_geometry_for_state, WorkAreaDip};

        let mut state = AppState {
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        state.config.scale = PanelScale::Standard;
        state.notes.editing = true;
        state.notes.text = "Catatan singkat".into();
        let area = WorkAreaDip::default();
        let one = compute_geometry_for_state(&state, area, 1.);
        assert_eq!(one.local_body.height, 194.);

        state.notes.text = "First line\nBaris kedua\nThird line".into();
        state.notes.editing = false;
        let three = compute_geometry_for_state(&state, area, 2.);
        assert_eq!(three.local_body.height, 214.);
        assert_eq!(three.local_body.y, one.local_body.y);
        assert_eq!(three.notes.text.height, LINE_HEIGHT * 3.);

        state.notes.text = "Catatan panjang untuk melihat perubahan tinggi. "
            .repeat(20)
            .into();
        let wrapped = compute_geometry_for_state(&state, area, 2.);
        assert_eq!(wrapped.local_body.height, 252.);
        assert!(
            NoteLayout::open(&state.notes.text, wrapped.notes.text.width)
                .unwrap()
                .max_scroll(wrapped.notes.text.height)
                > 0.
        );
        assert!(wrapped.notes.text.bottom() <= wrapped.notes.card.bottom());
        assert!(wrapped.notes.card.bottom() <= wrapped.notes.footer.y);
    }
}
