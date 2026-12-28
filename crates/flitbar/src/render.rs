use std::collections::HashMap;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_RANGE, IDWriteTextFormat,
    IDWriteTextLayout,
};
use windows::core::{Result, w};

use crate::canvas::{Canvas, width};
use crate::catalog::Pixels;
use crate::search::{Action, Icon, Row};
use crate::theme::{Metrics, Theme};

pub const MARGIN: f32 = 8.0;
/// Width of the button that opens the settings.
pub const GEAR: f32 = 48.0;

pub struct View<'a> {
    pub text: &'a str,
    pub placeholder: &'a str,
    pub cursor: u32,
    pub selection: (u32, u32),
    pub caret: bool,
    pub rows: &'a [Row],
    pub selected: usize,
    /// Where the highlight is, in rows. Between two rows while it moves.
    pub highlight: f32,
    /// Whether the mouse is over the way to the settings.
    pub gear: bool,
    /// What Enter does with the selected row.
    pub hint: &'a str,
    pub metrics: &'a Metrics,
    pub theme: &'a Theme,
    pub icons: &'a HashMap<String, Pixels>,
}

struct Formats {
    query: IDWriteTextFormat,
    title: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
}

pub struct Renderer {
    canvas: Canvas,
    formats: Formats,
    bitmaps: HashMap<String, ID2D1Bitmap1>,
}

impl Renderer {
    /// Draws at the largest size the window can get. The window clips what it does not show, so growing
    /// needs no new buffers.
    pub fn new(window: HWND, metrics: &Metrics, scale: f32) -> Result<Self> {
        let canvas = Canvas::new(window, metrics.width, metrics.height(metrics.rows), scale)?;
        let formats = Formats {
            query: canvas.format("Segoe UI Variable Display", metrics.query_size)?,
            title: canvas.format("Segoe UI Variable Text", metrics.title_size)?,
            detail: canvas.format("Segoe UI Variable Text", metrics.detail_size)?,
            glyph: canvas.format("Segoe Fluent Icons", metrics.icon * 0.62)?,
        };
        canvas.center(&formats.glyph)?;
        canvas.trim(&formats.title)?;
        canvas.trim(&formats.detail)?;
        Ok(Self { canvas, formats, bitmaps: HashMap::new() })
    }

    pub fn draw(&mut self, view: &View) -> Result<()> {
        self.canvas.begin(view.theme);
        let drawn = self.draw_bar(view).and_then(|()| self.draw_rows(view));
        self.canvas.end()?;
        drawn
    }

    fn draw_bar(&self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        let left = MARGIN + 10.0;
        self.canvas.magnifier(left + metrics.icon / 2.0, metrics.bar / 2.0, metrics.query_size * 0.36, theme.muted);
        let left = left + metrics.icon + 14.0;
        let width = metrics.width - left - 20.0;
        let (shown, color) =
            if view.text.is_empty() { (view.placeholder, theme.muted) } else { (view.text, theme.text) };
        let layout = self.canvas.layout(shown, &self.formats.query, width, metrics.bar)?;
        let caret = if view.text.is_empty() { 0.0 } else { offset(&layout, view.cursor)? };
        // Long queries scroll so the cursor stays visible.
        let origin = left - (caret - width + 2.0).max(0.0);
        let half = metrics.query_size * 0.62;
        let (top, bottom) = (metrics.bar / 2.0 - half, metrics.bar / 2.0 + half);
        // SAFETY: see `draw`.
        unsafe {
            let clip = D2D_RECT_F { left: left - 1.0, top: 0.0, right: left + width + 4.0, bottom: metrics.bar };
            self.canvas.context.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if view.selection.0 != view.selection.1 {
                let (start, end) = (offset(&layout, view.selection.0)?, offset(&layout, view.selection.1)?);
                self.canvas.fill(origin + start, top, origin + end, bottom, 3.0, theme.selection);
            }
            self.canvas.text_at(&layout, origin, 0.0, color);
            if view.caret {
                self.canvas.fill(origin + caret, top, origin + caret + 2.0, bottom, 1.0, theme.accent);
            }
            self.canvas.context.PopAxisAlignedClip();
        }
        if view.text.is_empty() {
            let layout = self.canvas.layout("\u{E713}", &self.formats.glyph, GEAR, metrics.bar)?;
            let color = if view.gear { theme.accent } else { theme.muted };
            self.canvas.text_at(&layout, metrics.width - MARGIN - GEAR, 0.0, color);
        }
        if !view.rows.is_empty() {
            self.canvas.fill(0.0, metrics.bar - 1.0, metrics.width, metrics.bar, 0.0, theme.line);
        }
        Ok(())
    }

    fn draw_rows(&mut self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        if !view.rows.is_empty() {
            let top = metrics.bar + crate::theme::FOOT / 2.0 + view.highlight * metrics.row;
            let (right, bottom) = (metrics.width - MARGIN, top + metrics.row - 1.0);
            self.canvas.fill(MARGIN, top + 1.0, right, bottom, 8.0, theme.selection);
        }
        for (index, row) in view.rows.iter().enumerate() {
            let selected = index == view.selected;
            let top = metrics.bar + crate::theme::FOOT / 2.0 + index as f32 * metrics.row;
            let left = MARGIN + 10.0;
            self.draw_icon(view, row, left, top + (metrics.row - metrics.icon) / 2.0, selected)?;

            let right = metrics.width - MARGIN - 12.0;
            let side = if selected && !view.hint.is_empty() {
                format!("{}  {RETURN_KEY}", view.hint)
            } else {
                row.detail.clone()
            };
            let side_units = side.encode_utf16().count() as u32;
            let side = self.canvas.layout(&side, &self.formats.detail, 260.0, metrics.row)?;
            if selected && !view.hint.is_empty() {
                let key = DWRITE_TEXT_RANGE { startPosition: side_units - 1, length: 1 };
                // SAFETY: the range is the last character of the layout.
                unsafe { side.SetFontFamilyName(w!("Segoe Fluent Icons"), key)? };
            }
            let side_width = width(&side)?;
            let color = if selected && !view.hint.is_empty() { theme.accent } else { theme.muted };
            self.canvas.text_at(&side, right - side_width, top, color);

            // Files often share a name, so the folder stays next to what Enter does.
            let mut side_width = side_width;
            if selected && matches!(row.action, Action::File { .. }) {
                let folder = self.canvas.layout(&row.detail, &self.formats.detail, 220.0, metrics.row)?;
                side_width += width(&folder)? + 16.0;
                self.canvas.text_at(&folder, right - side_width, top, theme.muted);
            }

            let left = left + metrics.icon + 14.0;
            let title =
                self.canvas.layout(&row.title, &self.formats.title, right - side_width - 16.0 - left, metrics.row)?;
            for range in utf16_ranges(&row.title, &row.positions) {
                // SAFETY: the layout accepts any range and ignores what is out of bounds.
                unsafe { title.SetFontWeight(BOLD, range)? };
            }
            self.canvas.text_at(&title, left, top, theme.text);
        }
        Ok(())
    }

    fn draw_icon(&mut self, view: &View, row: &Row, left: f32, top: f32, selected: bool) -> Result<()> {
        let size = view.metrics.icon;
        let area = D2D_RECT_F { left, top, right: left + size, bottom: top + size };
        let glyph = match row.icon {
            Icon::Glyph(glyph) => glyph,
            Icon::Shell => {
                let Some((id, pixels)) = row.icon_key().and_then(|id| view.icons.get(&id).map(|pixels| (id, pixels)))
                else {
                    return Ok(());
                };
                if !self.bitmaps.contains_key(&id) {
                    self.bitmaps.insert(id.clone(), self.canvas.upload(pixels)?);
                }
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: see `draw`.
                unsafe { self.canvas.context.DrawBitmap(&self.bitmaps[&id], Some(&area), 1.0, mode, None, None) };
                return Ok(());
            }
        };
        let layout = self.canvas.layout(glyph.encode_utf8(&mut [0; 4]), &self.formats.glyph, size, size)?;
        self.canvas.text_at(&layout, left, top, if selected { view.theme.accent } else { view.theme.muted });
        Ok(())
    }
}

/// The return key in Segoe Fluent Icons.
const RETURN_KEY: char = '\u{E751}';
const BOLD: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_BOLD;

fn offset(layout: &IDWriteTextLayout, position: u32) -> Result<f32> {
    let (mut x, mut y, mut metrics) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    // SAFETY: all out pointers are valid for the call.
    unsafe { layout.HitTestTextPosition(position, false, &mut x, &mut y, &mut metrics)? };
    Ok(x)
}

/// DirectWrite counts UTF-16 units, the matcher counts characters.
fn utf16_ranges(text: &str, positions: &[u32]) -> Vec<DWRITE_TEXT_RANGE> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (index, character) in text.chars().enumerate() {
        let length = character.len_utf16() as u32;
        if positions.binary_search(&(index as u32)).is_ok() {
            ranges.push(DWRITE_TEXT_RANGE { startPosition: start, length });
        }
        start += length;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_land_on_the_right_units() {
        let ranges = utf16_ranges("🦀 ab", &[0, 3]);
        let ranges: Vec<_> = ranges.iter().map(|range| (range.startPosition, range.length)).collect();
        assert_eq!(ranges, [(0, 2), (4, 1)]);
    }
}
