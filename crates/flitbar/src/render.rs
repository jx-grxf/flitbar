use std::collections::HashMap;

use flitbar_core::filter::Filter;
use flitbar_core::language::tr;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::{Result, w};

use crate::canvas::{Canvas, width};
use crate::catalog::{PICTURE, Pixels};
use crate::preview::{Content, Preview};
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
    /// From 0 when the rows appear to 1.
    pub appear: f32,
    /// Whether the mouse is over the way to the settings.
    pub gear: bool,
    /// Shows the way to the menu of the history in its place.
    pub more: bool,
    /// What Enter does with the selected row.
    pub hint: &'a str,
    pub metrics: &'a Metrics,
    pub theme: &'a Theme,
    pub icons: &'a HashMap<String, Pixels>,
    /// Below the only row, which is its file.
    pub preview: Option<&'a Preview>,
    pub filters: &'a [Filter],
    pub filter: Option<Filter>,
    pub filter_hover: Option<Filter>,
    /// Whether files can be previewed.
    pub previews: bool,
}

struct Formats {
    query: IDWriteTextFormat,
    title: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    small_glyph: IDWriteTextFormat,
    code: IDWriteTextFormat,
}

pub struct Renderer {
    canvas: Canvas,
    formats: Formats,
    bitmaps: HashMap<String, ID2D1Bitmap1>,
    /// From where to where the way to the preview is in the selected row.
    pub link: Option<(f32, f32)>,
    /// The kinds below the bar, from where to where.
    pub chips: Vec<(Filter, f32, f32)>,
    /// The picture of the preview with this number.
    picture: Option<(u64, ID2D1Bitmap1)>,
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
            small_glyph: canvas.format("Segoe Fluent Icons", 14.0)?,
            code: canvas.format("Cascadia Mono", metrics.detail_size)?,
        };
        canvas.center(&formats.glyph)?;
        canvas.center(&formats.small_glyph)?;
        canvas.trim(&formats.title)?;
        canvas.trim(&formats.detail)?;
        Ok(Self { canvas, formats, bitmaps: HashMap::new(), link: None, chips: Vec::new(), picture: None })
    }

    /// Lets go of the small pictures, they may be others next time.
    pub fn forget_pictures(&mut self) {
        self.bitmaps.retain(|key, _| !key.starts_with(PICTURE));
    }

    pub fn draw(&mut self, view: &View) -> Result<()> {
        self.canvas.begin(view.theme);
        let drawn = self
            .draw_bar(view)
            .and_then(|()| self.draw_filters(view))
            .and_then(|()| self.draw_rows(view))
            .and_then(|()| self.draw_preview(view));
        self.canvas.end()?;
        drawn
    }

    fn draw_bar(&self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        let left = MARGIN + 10.0;
        self.canvas.magnifier(left + metrics.icon / 2.0, metrics.bar / 2.0, metrics.query_size * 0.36, theme.muted);
        let left = left + metrics.icon + 14.0;
        let width = metrics.width - left - if view.more { MARGIN + GEAR } else { 20.0 };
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
        if view.text.is_empty() || view.more {
            let glyph = if view.more { "\u{E712}" } else { "\u{E713}" };
            let layout = self.canvas.layout(glyph, &self.formats.glyph, GEAR, metrics.bar)?;
            let color = if view.gear { theme.accent } else { theme.muted };
            self.canvas.text_at(&layout, metrics.width - MARGIN - GEAR, 0.0, color);
        }
        if !view.rows.is_empty() || metrics.filters > 0.0 {
            self.canvas.fill(0.0, metrics.bar - 1.0, metrics.width, metrics.bar, 0.0, theme.line);
        }
        Ok(())
    }

    fn draw_filters(&mut self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        self.chips.clear();
        if view.filters.is_empty() {
            return Ok(());
        }
        const ICON: f32 = 16.0;
        const GAP: f32 = 6.0;
        let (top, bottom) = (metrics.bar + 6.0, metrics.top() - 4.0);
        let room = metrics.width - 2.0 * MARGIN;
        let mut names = Vec::new();
        for filter in view.filters {
            let name = self.canvas.layout(filter.name(), &self.formats.detail, 200.0, bottom - top)?;
            names.push((width(&name)?, name));
        }
        let count = names.len() as f32;
        let fixed = count * (ICON + GAP);
        // What is left goes evenly around the names. Without enough of it only the icons stay.
        let around = |names: f32| ((room - fixed - names) / count).min(24.0);
        let all = around(names.iter().map(|(width, _)| width).sum());
        let named = all >= 10.0;
        let around = if named { all } else { 18.0 };
        let mut left = MARGIN;
        for (&filter, (wide, name)) in view.filters.iter().zip(&names) {
            let (chosen, hovered) = (view.filter == Some(filter), view.filter_hover == Some(filter));
            let shown = named || chosen;
            let right = left + around + ICON + if shown { GAP + wide } else { 0.0 };
            if chosen || hovered {
                let color = if chosen { theme.accent } else { theme.line };
                self.canvas.fill(left, top, right, bottom, (bottom - top) / 2.0, color);
            }
            let color = match (chosen, hovered) {
                (true, _) => theme.on_accent,
                (_, true) => theme.text,
                _ => theme.muted,
            };
            let glyph = self.canvas.layout(filter.glyph(), &self.formats.small_glyph, ICON, bottom - top)?;
            self.canvas.text_at(&glyph, left + around / 2.0, top, color);
            if shown {
                self.canvas.text_at(name, left + around / 2.0 + ICON + GAP, top, color);
            }
            self.chips.push((filter, left, right));
            left = right;
        }
        if !view.rows.is_empty() {
            self.canvas.fill(0.0, metrics.top() - 1.0, metrics.width, metrics.top(), 0.0, theme.line);
        }
        Ok(())
    }

    fn draw_rows(&mut self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        self.link = None;
        if !view.rows.is_empty() {
            let top = metrics.top() + crate::theme::FOOT / 2.0 + view.highlight * metrics.row;
            let (right, bottom) = (metrics.width - MARGIN, top + metrics.row - 1.0);
            self.canvas.fade(view.appear);
            self.canvas.fill(MARGIN, top + 1.0, right, bottom, 8.0, theme.selection);
        }
        for (index, row) in view.rows.iter().enumerate() {
            let selected = index == view.selected;
            let update = matches!(row.action, Action::ShowUpdate(_));
            // One after the other, and readable from the first frame.
            let there = (view.appear * (1.0 + 0.12 * view.rows.len() as f32) - 0.12 * index as f32).clamp(0.0, 1.0);
            let opacity = 0.35 + 0.65 * there;
            self.canvas.fade(opacity);
            let top = metrics.top() + crate::theme::FOOT / 2.0 + index as f32 * metrics.row + (1.0 - there) * 6.0;
            if update {
                // It may be noticed, also while something else is selected.
                let color = D2D1_COLOR_F { a: 0.16, ..theme.accent };
                let (right, bottom) = (metrics.width - MARGIN, top + metrics.row - 1.0);
                self.canvas.fill(MARGIN, top + 1.0, right, bottom, 8.0, color);
            }
            let left = MARGIN + 10.0;
            self.draw_icon(view, row, left, top + (metrics.row - metrics.icon) / 2.0, selected, opacity)?;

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

            // Files often share a name, so the folder stays next to what Enter does. The same goes for what
            // is known about a project.
            let mut side_width = side_width;
            if selected && view.previews && row.can_preview() {
                let text = if view.preview.is_some() {
                    format!("\u{2190}  {}", tr("Back"))
                } else {
                    format!("{}  \u{2192}", tr("Preview"))
                };
                let link = self.canvas.layout(&text, &self.formats.detail, 120.0, metrics.row)?;
                let end = right - side_width - 18.0;
                let start = end - width(&link)?;
                self.canvas.text_at(&link, start, top, theme.accent);
                self.link = Some((start - 8.0, end + 8.0));
                side_width = right - start;
            }
            let known = matches!(
                row.action,
                Action::File { .. }
                    | Action::Repository(_)
                    | Action::Start { .. }
                    | Action::Enable(_)
                    | Action::ShowUpdate(_)
                    | Action::Paste(_)
                    | Action::Forget(_)
            );
            if selected && known {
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
        self.canvas.fade(1.0);
        Ok(())
    }

    fn draw_preview(&mut self, view: &View) -> Result<()> {
        let Some(preview) = view.preview else {
            self.picture = None;
            return Ok(());
        };
        let Some(content) = &preview.content else { return Ok(()) };
        let (metrics, theme) = (view.metrics, view.theme);
        let left = MARGIN + 10.0;
        let top = metrics.top() + crate::theme::FOOT / 2.0 + metrics.row + 6.0;
        let (width, height) = (metrics.width - 2.0 * left, metrics.height(metrics.rows) - top - left);
        let shown = preview.shown.value;
        self.canvas.fade(shown);
        match content {
            Content::Picture(pixels) => {
                if self.picture.as_ref().is_none_or(|(number, _)| *number != preview.number) {
                    self.picture = Some((preview.number, self.canvas.upload(pixels)?));
                }
                let Some((_, bitmap)) = &self.picture else { return Ok(()) };
                let (wide, high) = (pixels.width as f32, pixels.height as f32);
                // It grows the last bit into its place.
                // Small pictures keep their size.
                let scale = (width / wide).min(height / high).min(1.0) * (0.96 + 0.04 * shown);
                let (wide, high) = (wide * scale, high * scale);
                let (x, y) = (left + (width - wide) / 2.0, top + (height - high) / 2.0);
                let area = D2D_RECT_F { left: x, top: y, right: x + wide, bottom: y + high };
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: see `draw`.
                unsafe { self.canvas.context.DrawBitmap(bitmap, Some(&area), shown, mode, None, None) };
            }
            Content::Text(text) => {
                self.canvas.fill(left, top, left + width, top + height, 8.0, theme.line);
                let layout = self.canvas.layout(text, &self.formats.code, width - 28.0, height - 20.0)?;
                let clip = D2D_RECT_F { left, top: top + 8.0, right: left + width - 8.0, bottom: top + height - 8.0 };
                // SAFETY: see `draw`. The clip is popped right below.
                unsafe {
                    layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                    layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    self.canvas.context.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    self.canvas.text_at(&layout, left + 14.0, top + 10.0, theme.text);
                    self.canvas.context.PopAxisAlignedClip();
                }
            }
            Content::Nothing(why) => {
                let layout = self.canvas.layout(why, &self.formats.title, width, height)?;
                let end = crate::canvas::width(&layout)?;
                self.canvas.text_at(&layout, left + (width - end) / 2.0, top, theme.muted);
            }
        }
        self.canvas.fade(1.0);
        Ok(())
    }

    fn draw_icon(&mut self, view: &View, row: &Row, left: f32, top: f32, selected: bool, opacity: f32) -> Result<()> {
        let size = view.metrics.icon;
        let area = D2D_RECT_F { left, top, right: left + size, bottom: top + size };
        let glyph = match row.icon {
            Icon::Glyph(glyph) => glyph,
            Icon::Swatch(rgb) => {
                let inset = size * 0.12;
                let (right, bottom) = (left + size - inset, top + size - inset);
                self.canvas.fill(left + inset, top + inset, right, bottom, size * 0.2, crate::theme::rgba(rgb, 1.0));
                return Ok(());
            }
            Icon::Shell => {
                let keys = [row.picture_key(), row.icon_key()].into_iter().flatten();
                let Some((id, pixels)) = keys.filter_map(|id| view.icons.get(&id).map(|pixels| (id, pixels))).next()
                else {
                    return Ok(());
                };
                if !self.bitmaps.contains_key(&id) {
                    self.bitmaps.insert(id.clone(), self.canvas.upload(pixels)?);
                }
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: see `draw`.
                unsafe { self.canvas.context.DrawBitmap(&self.bitmaps[&id], Some(&area), opacity, mode, None, None) };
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
