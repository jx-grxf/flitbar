//! Drawing into a window with Direct2D, shared by the search window and the settings.

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::*;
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
use crate::theme::Theme;

const PIXELS: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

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

/// Sizes and positions are in device independent pixels.
pub struct Canvas {
    pub context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    swap_chain: IDXGISwapChain1,
    text: IDWriteFactory,
    smoothing: Smoothing,
    // The visual tree lives as long as these do.
    _composition: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Canvas {
    pub fn new(window: HWND, width: f32, height: f32, scale: f32) -> Result<Self> {
        // SAFETY: plain COM creation calls, every out pointer lives through its call and `window` is ours.
        unsafe {
            let device = create_device()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let description = DXGI_SWAP_CHAIN_DESC1 {
                Width: (width * scale).ceil() as u32,
                Height: (height * scale).ceil() as u32,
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
            let smoothing = Smoothing::new(&text)?;
            let _composition = (composition, composition_target, visual);
            Ok(Self { context, brush, swap_chain, text, smoothing, _composition })
        }
    }

    /// Starts a picture. Everything drawn before `end` appears at once.
    pub fn begin(&self, theme: &Theme) {
        // ClearType is sharper but needs an opaque background.
        let (mode, params) = if theme.glass {
            (D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, &self.smoothing.gray)
        } else {
            (D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, &self.smoothing.cleartype)
        };
        // SAFETY: drawing calls between `BeginDraw` and `EndDraw` on the thread that owns the context.
        unsafe {
            self.brush.SetOpacity(1.0);
            self.context.BeginDraw();
            self.context.SetTextAntialiasMode(mode);
            self.context.SetTextRenderingParams(params);
            self.context.Clear(Some(&theme.tint));
        }
    }

    pub fn end(&self) -> Result<()> {
        // SAFETY: see `begin`.
        unsafe {
            self.context.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    /// How opaque everything is that is drawn from now on.
    pub fn fade(&self, opacity: f32) {
        // SAFETY: no pointers involved.
        unsafe { self.brush.SetOpacity(opacity) };
    }

    /// Text on one line, centred vertically.
    pub fn format(&self, family: &str, size: f32) -> Result<IDWriteTextFormat> {
        // SAFETY: the strings live through the call.
        unsafe {
            let format = self.text.CreateTextFormat(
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
        }
    }

    pub fn center(&self, format: &IDWriteTextFormat) -> Result<()> {
        // SAFETY: no pointers involved.
        unsafe { format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER) }
    }

    /// Ends text that is too long with an ellipsis. Of a path the last folder stays.
    pub fn trim(&self, format: &IDWriteTextFormat) -> Result<()> {
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: '\\'.into(),
            delimiterCount: 1,
        };
        // SAFETY: `trimming` lives through the call.
        unsafe { format.SetTrimming(&trimming, &self.text.CreateEllipsisTrimmingSign(format)?) }
    }

    pub fn wrap(&self, format: &IDWriteTextFormat) -> Result<()> {
        // SAFETY: no pointers involved.
        unsafe {
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)
        }
    }

    pub fn outline(&self, area: D2D_RECT_F, radius: f32, thickness: f32, color: D2D1_COLOR_F) {
        let shape = D2D1_ROUNDED_RECT { rect: area, radiusX: radius, radiusY: radius };
        // SAFETY: see `begin`.
        unsafe {
            self.brush.SetColor(&color);
            self.context.DrawRoundedRectangle(&shape, &self.brush, thickness, None);
        }
    }

    pub fn upload(&self, pixels: &Pixels) -> Result<ID2D1Bitmap1> {
        let size = D2D_SIZE_U { width: pixels.width, height: pixels.height };
        let properties = D2D1_BITMAP_PROPERTIES1 { pixelFormat: PIXELS, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        debug_assert_eq!(pixels.data.len(), (pixels.width * pixels.height * 4) as usize);
        // SAFETY: `data` holds `height` rows of `width * 4` bytes.
        unsafe { self.context.CreateBitmap(size, Some(pixels.data.as_ptr().cast()), pixels.width * 4, &properties) }
    }

    pub fn magnifier(&self, x: f32, y: f32, radius: f32, color: D2D1_COLOR_F) {
        let (x, y) = (x - radius * 0.2, y - radius * 0.2);
        let edge = radius * 0.72;
        // SAFETY: see `begin`.
        unsafe {
            self.brush.SetColor(&color);
            let circle = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: radius, radiusY: radius };
            self.context.DrawEllipse(&circle, &self.brush, 2.0, None);
            let end = edge + radius * 0.75;
            let (from, to) = (Vector2 { x: x + edge, y: y + edge }, Vector2 { x: x + end, y: y + end });
            self.context.DrawLine(from, to, &self.brush, 2.2, None);
        }
    }

    pub fn fill(&self, left: f32, top: f32, right: f32, bottom: f32, radius: f32, color: D2D1_COLOR_F) {
        let shape =
            D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left, top, right, bottom }, radiusX: radius, radiusY: radius };
        // SAFETY: see `begin`.
        unsafe {
            self.brush.SetColor(&color);
            self.context.FillRoundedRectangle(&shape, &self.brush);
        }
    }

    pub fn text_at(&self, layout: &IDWriteTextLayout, left: f32, top: f32, color: D2D1_COLOR_F) {
        // SAFETY: see `begin`.
        unsafe {
            self.brush.SetColor(&color);
            let origin = Vector2 { x: left, y: top };
            self.context.DrawTextLayout(origin, layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    pub fn layout(&self, text: &str, format: &IDWriteTextFormat, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: DirectWrite copies the text.
        unsafe { self.text.CreateTextLayout(&text, format, width.max(0.0), height) }
    }
}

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
    // The software renderer of Windows. A graphics driver brings about 45 MB of memory and two dozen threads
    // into the process, for a small window that is drawn once per keystroke.
    create(D3D_DRIVER_TYPE_WARP).or_else(|_| create(D3D_DRIVER_TYPE_HARDWARE))
}

pub fn width(layout: &IDWriteTextLayout) -> Result<f32> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { layout.GetMetrics(&mut metrics)? };
    Ok(metrics.width)
}
