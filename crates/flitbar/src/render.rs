use std::collections::HashMap;

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateDevice, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_GRID_FIT_MODE_DISABLED, DWRITE_HIT_TEST_METRICS,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFactory3, IDWriteRenderingParams3,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::Vector2;

use crate::catalog::Pixels;
use crate::search::{Icon, Row};
use crate::theme::{Metrics, Theme};

const MARGIN: f32 = 8.0;
const PLACEHOLDER: &str = "Search apps and projects";

pub struct View<'a> {
    pub text: &'a str,
    pub cursor: u32,
    pub selection: (u32, u32),
    pub caret: bool,
    pub rows: &'a [Row],
    pub selected: usize,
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

/// How text is smoothed on glass and on a solid colour.
struct Smoothing {
    gray: IDWriteRenderingParams3,
    cleartype: IDWriteRenderingParams3,
}

impl Smoothing {
    /// Takes over what the user set in the ClearType tuner, but always smooths vertically too.
    fn new(factory: &IDWriteFactory) -> Result<Self> {
        // SAFETY: plain COM calls without pointers.
        unsafe {
            let system = factory.CreateRenderingParams()?;
            let factory: IDWriteFactory3 = factory.cast()?;
            let create = |cleartype_level| {
                factory.CreateCustomRenderingParams(
                    system.GetGamma(),
                    system.GetEnhancedContrast(),
                    system.GetEnhancedContrast(),
                    cleartype_level,
                    system.GetPixelGeometry(),
                    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                    DWRITE_GRID_FIT_MODE_DISABLED,
                )
            };
            Ok(Self { gray: create(0.0)?, cleartype: create(system.GetClearTypeLevel())? })
        }
    }
}

pub struct Renderer {
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    swap_chain: IDXGISwapChain1,
    text: IDWriteFactory,
    formats: Formats,
    smoothing: Smoothing,
    bitmaps: HashMap<String, ID2D1Bitmap1>,
    // The visual tree lives as long as these do.
    _composition: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Renderer {
    /// Draws at the largest size the window can get. The window clips what it does not show, so growing
    /// needs no new buffers.
    pub fn new(window: HWND, metrics: &Metrics, scale: f32) -> Result<Self> {
        // SAFETY: plain COM creation calls, every out pointer lives through its call and `window` is ours.
        unsafe {
            let device = create_device()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let description = DXGI_SWAP_CHAIN_DESC1 {
                Width: (metrics.width * scale).ceil() as u32,
                Height: (metrics.height(metrics.rows) * scale).ceil() as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap_chain = factory.CreateSwapChainForComposition(&device, &description, None)?;

            let context = D2D1CreateDevice(&dxgi, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetDpi(96.0 * scale, 96.0 * scale);
            let target = context.CreateBitmapFromDxgiSurface(
                &swap_chain.GetBuffer::<IDXGISurface>(0)?,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: PIXELS,
                    dpiX: 96.0 * scale,
                    dpiY: 96.0 * scale,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                }),
            )?;
            context.SetTarget(&target);
            let brush = context.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;

            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let composition_target = composition.CreateTargetForHwnd(window, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            composition_target.SetRoot(&visual)?;
            composition.Commit()?;

            let text: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = |family: &str, size: f32| -> Result<IDWriteTextFormat> {
                let format = text.CreateTextFormat(
                    &HSTRING::from(family),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(format)
            };
            let smoothing = Smoothing::new(&text)?;
            let formats = Formats {
                query: format("Segoe UI Variable Display", metrics.query_size)?,
                title: format("Segoe UI Variable Text", metrics.title_size)?,
                detail: format("Segoe UI Variable Text", metrics.detail_size)?,
                glyph: format("Segoe Fluent Icons", metrics.icon * 0.62)?,
            };
            formats.glyph.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            for format in [&formats.title, &formats.detail] {
                let trimming =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&trimming, &text.CreateEllipsisTrimmingSign(format)?)?;
            }
            let _composition = (composition, composition_target, visual);
            Ok(Self { context, brush, swap_chain, text, formats, smoothing, bitmaps: HashMap::new(), _composition })
        }
    }

    pub fn draw(&mut self, view: &View) -> Result<()> {
        // SAFETY: drawing calls between `BeginDraw` and `EndDraw` on the thread that owns the context.
        unsafe {
            // ClearType is sharper but needs an opaque background.
            let (mode, params) = if view.theme.glass {
                (D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, &self.smoothing.gray)
            } else {
                (D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, &self.smoothing.cleartype)
            };
            self.context.BeginDraw();
            self.context.SetTextAntialiasMode(mode);
            self.context.SetTextRenderingParams(params);
            self.context.Clear(Some(&view.theme.tint));
            let drawn = self.draw_bar(view).and_then(|()| self.draw_rows(view));
            self.context.EndDraw(None, None)?;
            drawn?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    fn draw_bar(&self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        let left = MARGIN + 10.0;
        self.magnifier(left + metrics.icon / 2.0, metrics.bar / 2.0, metrics.query_size * 0.36, theme.muted);
        let left = left + metrics.icon + 14.0;
        let width = metrics.width - left - 20.0;
        let (shown, color) = if view.text.is_empty() { (PLACEHOLDER, theme.muted) } else { (view.text, theme.text) };
        let layout = self.layout(shown, &self.formats.query, width, metrics.bar)?;
        let caret = if view.text.is_empty() { 0.0 } else { offset(&layout, view.cursor)? };
        // Long queries scroll so the cursor stays visible.
        let origin = left - (caret - width + 2.0).max(0.0);
        let half = metrics.query_size * 0.62;
        let (top, bottom) = (metrics.bar / 2.0 - half, metrics.bar / 2.0 + half);
        // SAFETY: see `draw`.
        unsafe {
            let clip = D2D_RECT_F { left: left - 1.0, top: 0.0, right: left + width + 4.0, bottom: metrics.bar };
            self.context.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if view.selection.0 != view.selection.1 {
                let (start, end) = (offset(&layout, view.selection.0)?, offset(&layout, view.selection.1)?);
                self.fill(origin + start, top, origin + end, bottom, 3.0, theme.selection);
            }
            self.text_at(&layout, origin, 0.0, color);
            if view.caret {
                self.fill(origin + caret, top, origin + caret + 2.0, bottom, 1.0, theme.accent);
            }
            self.context.PopAxisAlignedClip();
        }
        if !view.rows.is_empty() {
            self.fill(0.0, metrics.bar - 1.0, metrics.width, metrics.bar, 0.0, theme.line);
        }
        Ok(())
    }

    fn draw_rows(&mut self, view: &View) -> Result<()> {
        let (metrics, theme) = (view.metrics, view.theme);
        for (index, row) in view.rows.iter().enumerate() {
            let selected = index == view.selected;
            let top = metrics.bar + crate::theme::FOOT / 2.0 + index as f32 * metrics.row;
            if selected {
                let (right, bottom) = (metrics.width - MARGIN, top + metrics.row - 1.0);
                self.fill(MARGIN, top + 1.0, right, bottom, 8.0, theme.selection);
            }
            let left = MARGIN + 10.0;
            self.draw_icon(view, row, left, top + (metrics.row - metrics.icon) / 2.0, selected)?;

            let right = metrics.width - MARGIN - 12.0;
            let side = if selected && !view.hint.is_empty() {
                format!("{}  {RETURN_KEY}", view.hint)
            } else {
                row.detail.clone()
            };
            let side_units = side.encode_utf16().count() as u32;
            let side = self.layout(&side, &self.formats.detail, 260.0, metrics.row)?;
            if selected && !view.hint.is_empty() {
                let key = DWRITE_TEXT_RANGE { startPosition: side_units - 1, length: 1 };
                // SAFETY: the range is the last character of the layout.
                unsafe { side.SetFontFamilyName(w!("Segoe Fluent Icons"), key)? };
            }
            let side_width = width(&side)?;
            let color = if selected && !view.hint.is_empty() { theme.accent } else { theme.muted };
            self.text_at(&side, right - side_width, top, color);

            let left = left + metrics.icon + 14.0;
            let title = self.layout(&row.title, &self.formats.title, right - side_width - 16.0 - left, metrics.row)?;
            for range in utf16_ranges(&row.title, &row.positions) {
                // SAFETY: the layout accepts any range and ignores what is out of bounds.
                unsafe { title.SetFontWeight(BOLD, range)? };
            }
            self.text_at(&title, left, top, theme.text);
        }
        Ok(())
    }

    fn draw_icon(&mut self, view: &View, row: &Row, left: f32, top: f32, selected: bool) -> Result<()> {
        let size = view.metrics.icon;
        let area = D2D_RECT_F { left, top, right: left + size, bottom: top + size };
        let glyph = match row.icon {
            Icon::Glyph(glyph) => glyph,
            Icon::Shell => {
                let Some((id, pixels)) = row.id().and_then(|id| Some((id, view.icons.get(id)?))) else {
                    return Ok(());
                };
                if !self.bitmaps.contains_key(id) {
                    self.bitmaps.insert(id.to_owned(), self.upload(pixels)?);
                }
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: see `draw`.
                unsafe { self.context.DrawBitmap(&self.bitmaps[id], Some(&area), 1.0, mode, None, None) };
                return Ok(());
            }
        };
        let layout = self.layout(glyph.encode_utf8(&mut [0; 4]), &self.formats.glyph, size, size)?;
        self.text_at(&layout, left, top, if selected { view.theme.accent } else { view.theme.muted });
        Ok(())
    }

    fn upload(&self, pixels: &Pixels) -> Result<ID2D1Bitmap1> {
        let size = D2D_SIZE_U { width: pixels.width, height: pixels.height };
        let properties = D2D1_BITMAP_PROPERTIES1 { pixelFormat: PIXELS, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        debug_assert_eq!(pixels.data.len(), (pixels.width * pixels.height * 4) as usize);
        // SAFETY: `data` holds `height` rows of `width * 4` bytes.
        unsafe { self.context.CreateBitmap(size, Some(pixels.data.as_ptr().cast()), pixels.width * 4, &properties) }
    }

    fn magnifier(&self, x: f32, y: f32, radius: f32, color: D2D1_COLOR_F) {
        let (x, y) = (x - radius * 0.2, y - radius * 0.2);
        let edge = radius * 0.72;
        // SAFETY: see `draw`.
        unsafe {
            self.brush.SetColor(&color);
            let circle = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: radius, radiusY: radius };
            self.context.DrawEllipse(&circle, &self.brush, 2.0, None);
            let end = edge + radius * 0.75;
            let (from, to) = (Vector2 { x: x + edge, y: y + edge }, Vector2 { x: x + end, y: y + end });
            self.context.DrawLine(from, to, &self.brush, 2.2, None);
        }
    }

    fn fill(&self, left: f32, top: f32, right: f32, bottom: f32, radius: f32, color: D2D1_COLOR_F) {
        let shape =
            D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left, top, right, bottom }, radiusX: radius, radiusY: radius };
        // SAFETY: see `draw`.
        unsafe {
            self.brush.SetColor(&color);
            self.context.FillRoundedRectangle(&shape, &self.brush);
        }
    }

    fn text_at(&self, layout: &IDWriteTextLayout, left: f32, top: f32, color: D2D1_COLOR_F) {
        // SAFETY: see `draw`.
        unsafe {
            self.brush.SetColor(&color);
            let origin = Vector2 { x: left, y: top };
            self.context.DrawTextLayout(origin, layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    fn layout(&self, text: &str, format: &IDWriteTextFormat, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: DirectWrite copies the text.
        unsafe { self.text.CreateTextLayout(&text, format, width.max(0.0), height) }
    }
}

/// The return key in Segoe Fluent Icons.
const RETURN_KEY: char = '\u{E751}';
const BOLD: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_BOLD;
const PIXELS: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

fn create_device() -> Result<ID3D11Device> {
    // One small window does not need the worker threads some drivers start.
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT
        | D3D11_CREATE_DEVICE_SINGLETHREADED
        | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    let create = |driver| {
        let mut device = None;
        // SAFETY: `device` is a valid out pointer for the call.
        unsafe {
            let adapter = None::<&IDXGIAdapter>;
            D3D11CreateDevice(
                adapter,
                driver,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
        device.ok_or_else(windows::core::Error::from_thread)
    };
    // The software renderer keeps virtual machines and broken drivers working.
    create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))
}

fn offset(layout: &IDWriteTextLayout, position: u32) -> Result<f32> {
    let (mut x, mut y, mut metrics) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    // SAFETY: all out pointers are valid for the call.
    unsafe { layout.HitTestTextPosition(position, false, &mut x, &mut y, &mut metrics)? };
    Ok(x)
}

fn width(layout: &IDWriteTextLayout) -> Result<f32> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { layout.GetMetrics(&mut metrics)? };
    Ok(metrics.width)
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
