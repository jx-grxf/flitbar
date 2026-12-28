use flitbar_core::settings::Look;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{BOOL, PCWSTR, w};

/// Sizes in device independent pixels.
pub struct Metrics {
    pub width: f32,
    pub bar: f32,
    /// Height of the kinds below the bar, 0 without them.
    pub filters: f32,
    pub row: f32,
    pub icon: f32,
    pub rows: usize,
    pub query_size: f32,
    pub title_size: f32,
    pub detail_size: f32,
}

/// Space below the last row.
pub const FOOT: f32 = 8.0;

impl Metrics {
    pub fn new(look: Look, filters: bool) -> Self {
        let filters = |height| if filters { height } else { 0.0 };
        match look {
            Look::Compact => Self {
                width: 640.0,
                bar: 48.0,
                filters: filters(34.0),
                row: 36.0,
                icon: 20.0,
                rows: 12,
                query_size: 17.0,
                title_size: 13.5,
                detail_size: 12.0,
            },
            Look::Glass | Look::Neutral => Self {
                width: 720.0,
                bar: 64.0,
                filters: filters(42.0),
                row: 52.0,
                icon: 32.0,
                rows: 8,
                query_size: 23.0,
                title_size: 15.5,
                detail_size: 12.5,
            },
        }
    }

    /// Where the rows begin.
    pub fn top(&self) -> f32 {
        self.bar + self.filters
    }

    pub fn height(&self, rows: usize) -> f32 {
        if rows == 0 { self.top() } else { self.top() + rows as f32 * self.row + FOOT }
    }
}

pub struct Theme {
    pub dark: bool,
    /// Whether Windows shows what is behind the window. Without it the window is one solid colour.
    pub glass: bool,
    pub tint: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub muted: D2D1_COLOR_F,
    pub line: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub selection: D2D1_COLOR_F,
    /// Text on the accent colour.
    pub on_accent: D2D1_COLOR_F,
}

pub fn rgba(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let channel = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: channel(16), g: channel(8), b: channel(0), a }
}

impl Theme {
    pub fn current(look: Look) -> Self {
        Self::new(look, personalize(w!("EnableTransparency")))
    }

    /// For windows that never show what is behind them.
    pub fn solid(look: Look) -> Self {
        Self::new(look, false)
    }

    fn new(look: Look, glass: bool) -> Self {
        let dark = is_dark();
        let accent = match look {
            Look::Neutral if dark => lighter(windows_accent()),
            Look::Neutral => windows_accent(),
            Look::Glass | Look::Compact if dark => 0xFF8A45,
            Look::Glass | Look::Compact => 0xD9540B,
        };
        let selection = rgba(accent, if dark { 0.22 } else { 0.16 });
        // White is hard to read on light colours such as yellow.
        let brightness = (accent >> 16 & 0xFF) * 3 + (accent >> 8 & 0xFF) * 6 + (accent & 0xFF);
        let on_accent = rgba(if brightness > 1500 { 0x1A1B20 } else { 0xFFFFFF }, 1.0);
        if dark {
            Self {
                dark,
                glass,
                tint: if glass { rgba(0x14151B, 0.55) } else { rgba(0x26272D, 1.0) },
                text: rgba(0xF6F6F8, 1.0),
                muted: rgba(0xFFFFFF, 0.60),
                line: rgba(0xFFFFFF, 0.09),
                accent: rgba(accent, 1.0),
                selection,
                on_accent,
            }
        } else {
            Self {
                dark,
                glass,
                tint: if glass { rgba(0xFFFFFF, 0.55) } else { rgba(0xF7F7F9, 1.0) },
                text: rgba(0x17181D, 1.0),
                muted: rgba(0x000000, 0.62),
                line: rgba(0x000000, 0.09),
                accent: rgba(accent, 1.0),
                selection,
                on_accent,
            }
        }
    }
}

/// Halfway to white, so dark accent colours stay readable as text on a dark window.
fn lighter(rgb: u32) -> u32 {
    ((rgb & 0xFE_FEFE) >> 1) + 0x7F_7F7F
}

pub fn is_dark() -> bool {
    !personalize(w!("AppsUseLightTheme"))
}

/// A switch of the Windows colour settings, on if it was never touched.
fn personalize(name: PCWSTR) -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    // SAFETY: `value` is a DWORD and `size` holds its size, as RRF_RT_REG_DWORD requires.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    result.is_err() || value != 0
}

fn windows_accent() -> u32 {
    let (mut color, mut opaque) = (0u32, BOOL(0));
    // SAFETY: both out pointers are valid for the call.
    let result = unsafe { DwmGetColorizationColor(&mut color, &mut opaque) };
    if result.is_ok() { color & 0xFF_FFFF } else { 0x0078D4 }
}
