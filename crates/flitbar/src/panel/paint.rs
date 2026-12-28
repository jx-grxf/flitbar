//! Draws the items of a page.

use std::collections::HashMap;

use flitbar_core::features::Feature;
use flitbar_core::language::tr;
use flitbar_core::motion::Motion;
use flitbar_core::settings::Look;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::core::Result;

use super::demo::{Sign, demo};
use super::layout::{Action, Area, HEIGHT, Item, Part, SIDE, WIDTH};
use crate::canvas::{Canvas, width};
use crate::catalog::Pixels;
use crate::theme::{Theme, rgba};

/// Scrolling content ends above the buttons of the welcome.
pub const FOOT: f32 = 84.0;
const PAD: f32 = 16.0;

pub struct Painter {
    canvas: Canvas,
    title: IDWriteTextFormat,
    title_centered: IDWriteTextFormat,
    heading: IDWriteTextFormat,
    text: IDWriteTextFormat,
    text_centered: IDWriteTextFormat,
    label: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    key: IDWriteTextFormat,
    logo: Option<ID2D1Bitmap1>,
}

pub struct Scene<'a> {
    pub items: &'a [Item],
    pub theme: &'a Theme,
    pub logo: Option<&'a Pixels>,
    pub hovered: Option<&'a Action>,
    /// What Enter presses, shown with a frame.
    pub focused: Option<&'a Action>,
    pub scroll: f32,
    pub welcome: bool,
    /// From 0 when a page appears to 1, and from which side it comes.
    pub page: f32,
    pub from: f32,
    /// Where the mark of the current tab is.
    pub tab: f32,
    /// How far each switch is on.
    pub switches: &'a HashMap<String, Motion>,
    /// Seconds something has been busy.
    pub busy: f32,
    /// The bar of the download, from 0 to 1.
    pub progress: f32,
    /// Where scrolling content begins.
    pub top: f32,
    /// Seconds into the scene of the showcase.
    pub time: f32,
}

fn rect(area: &Area) -> D2D_RECT_F {
    D2D_RECT_F { left: area.left, top: area.top, right: area.left + area.width, bottom: area.top + area.height }
}

fn faint(color: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..color }
}

impl Painter {
    pub fn new(window: HWND, scale: f32) -> Result<Self> {
        let canvas = Canvas::new(window, WIDTH, HEIGHT, scale)?;
        let text = |size| canvas.format("Segoe UI Variable Text", size);
        let title = |size| canvas.format("Segoe UI Variable Display Semibold", size);
        let painter = Self {
            title: title(25.0)?,
            title_centered: title(27.0)?,
            heading: canvas.format("Segoe UI Variable Text Semibold", 13.0)?,
            text: text(13.5)?,
            text_centered: text(14.0)?,
            label: text(14.5)?,
            detail: text(12.5)?,
            glyph: canvas.format("Segoe Fluent Icons", 18.0)?,
            key: canvas.format("Segoe UI Variable Text Semibold", 15.0)?,
            logo: None,
            canvas,
        };
        for format in [&painter.title_centered, &painter.text_centered, &painter.glyph, &painter.key] {
            painter.canvas.center(format)?;
        }
        for format in [&painter.label, &painter.detail] {
            painter.canvas.trim(format)?;
        }
        painter.canvas.wrap(&painter.text)?;
        painter.canvas.wrap(&painter.text_centered)?;
        Ok(painter)
    }

    pub fn draw(&mut self, scene: &Scene) -> Result<()> {
        if self.logo.is_none()
            && let Some(pixels) = scene.logo
        {
            self.logo = Some(self.canvas.upload(pixels)?);
        }
        self.canvas.begin(scene.theme);
        let drawn = self.draw_items(scene);
        self.canvas.end()?;
        drawn
    }

    fn draw_items(&self, scene: &Scene) -> Result<()> {
        if !scene.welcome {
            self.canvas.fill(0.0, 0.0, SIDE, HEIGHT, 0.0, faint(scene.theme.text, 0.035));
            if let Some(tab) = scene.items.iter().find(|item| matches!(item.part, Part::Tab { .. })) {
                self.surface(&Area { top: scene.tab, ..tab.area }, scene.theme.selection);
            }
        }
        for item in scene.items.iter().filter(|item| !item.scrolls) {
            self.item(scene, item)?;
        }
        let first = scene.items.iter().filter(|item| item.scrolls).map(|item| item.area.top).reduce(f32::min);
        let Some(first) = first else { return Ok(()) };
        let clip = D2D_RECT_F {
            left: if scene.welcome { 0.0 } else { SIDE },
            top: if scene.welcome { first - 4.0 } else { scene.top },
            right: WIDTH,
            bottom: if scene.welcome { HEIGHT - FOOT } else { HEIGHT },
        };
        // SAFETY: between `begin` and `end`, and popped below on every way out.
        unsafe { self.canvas.context.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        let drawn = scene.items.iter().filter(|item| item.scrolls).try_for_each(|item| {
            let area = Area { top: item.area.top - scene.scroll, ..item.area };
            self.item(scene, &Item { area, ..item.clone() })
        });
        // SAFETY: matches the push above.
        unsafe { self.canvas.context.PopAxisAlignedClip() };
        drawn
    }

    fn write(&self, text: &str, format: &IDWriteTextFormat, area: Area, color: D2D1_COLOR_F) -> Result<f32> {
        let layout = self.canvas.layout(text, format, area.width, area.height)?;
        self.canvas.text_at(&layout, area.left, area.top, color);
        width(&layout)
    }

    fn surface(&self, area: &Area, color: D2D1_COLOR_F) {
        let shape = rect(area);
        self.canvas.fill(shape.left, shape.top, shape.right, shape.bottom, 8.0, color);
    }

    fn item(&self, scene: &Scene, item: &Item) -> Result<()> {
        let theme = scene.theme;
        let (left, opacity) =
            if item.stays() { (0.0, 1.0) } else { ((1.0 - scene.page) * scene.from * 26.0, scene.page) };
        self.canvas.fade(opacity);
        let area = &Area { left: item.area.left + left, ..item.area };
        let hovered = item.action.is_some() && scene.hovered == item.action.as_ref();
        let card = faint(theme.text, if hovered { 0.10 } else { 0.055 });
        match &item.part {
            Part::Logo => {
                if let Some(logo) = &self.logo {
                    // It grows into its place while the page comes in.
                    let size = area.height * (0.7 + 0.3 * scene.page);
                    let left = area.left + (area.width - size) / 2.0;
                    let top = area.top + (area.height - size) / 2.0;
                    let target = rect(&Area { left, top, width: size, height: size });
                    let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                    // SAFETY: between `begin` and `end`.
                    unsafe { self.canvas.context.DrawBitmap(logo, Some(&target), opacity, mode, None, None) };
                }
            }
            Part::Hero { busy } => {
                let (x, y) = (area.left + area.width / 2.0, area.top + area.height / 2.0);
                let breath = if *busy { 0.5 - 0.5 * (scene.busy * 2.6).cos() } else { 0.35 };
                // Many faint shapes on top of each other look like light.
                for ring in 0..14 {
                    let size = (area.height * 0.42 + ring as f32 * 6.5) * (0.92 + 0.14 * breath) * scene.page;
                    let light = faint(rgba(0xFF8A45, 1.0), 0.020 + 0.012 * breath);
                    self.canvas.fill(x - size, y - size, x + size, y + size, size, light);
                }
                if let Some(logo) = &self.logo {
                    let size = area.height * (0.7 + 0.3 * scene.page) * (1.0 + 0.03 * breath);
                    let target = rect(&Area { left: x - size / 2.0, top: y - size / 2.0, width: size, height: size });
                    let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                    // SAFETY: between `begin` and `end`.
                    unsafe { self.canvas.context.DrawBitmap(logo, Some(&target), opacity, mode, None, None) };
                }
            }
            Part::Note { text, detail } => {
                self.surface(area, faint(theme.text, 0.055));
                let glyph = Area { left: area.left + 12.0, width: 30.0, ..*area };
                self.write("\u{E735}", &self.glyph, glyph, theme.accent)?;
                if detail.is_empty() {
                    let line = Area { left: area.left + 54.0, width: area.width - 54.0 - PAD, ..*area };
                    self.write(text, &self.label, line, theme.text)?;
                } else {
                    self.two_lines(theme, area, area.left + 54.0, PAD, text, detail)?;
                }
            }
            Part::Progress { percent } => {
                let (left, right) = (area.left, area.left + area.width);
                let (top, bottom) = (area.top + 26.0, area.top + 34.0);
                self.write(&format!("{percent} %"), &self.text_centered, Area { height: 20.0, ..*area }, theme.text)?;
                self.canvas.fill(left, top, right, bottom, 4.0, faint(theme.text, 0.12));
                let end = left + area.width * scene.progress;
                if end > left + 8.0 {
                    self.canvas.fill(left, top, end, bottom, 4.0, theme.accent);
                    // A light runs along what is there already.
                    let at = left - 70.0 + (end - left + 70.0) * (scene.busy / 1.3).fract();
                    let light = (at.max(left), (at + 70.0).min(end));
                    self.canvas.fill(light.0, top, light.1.max(light.0), bottom, 4.0, faint(theme.text, 0.30));
                }
            }
            Part::Title { text, centered } => {
                self.write(text, if *centered { &self.title_centered } else { &self.title }, *area, theme.text)?;
            }
            Part::Heading(text) => {
                self.write(text, &self.heading, *area, theme.text)?;
            }
            Part::Text { text, centered } => {
                self.write(text, if *centered { &self.text_centered } else { &self.text }, *area, theme.muted)?;
            }
            Part::Problem(text) => {
                let format = if scene.welcome { &self.text_centered } else { &self.text };
                self.write(text, format, *area, theme.accent)?;
            }
            Part::Keys(keys) => self.keys(theme, area, keys, card, scene.welcome)?,
            Part::Button { text, main } => {
                let (back, front) = if *main {
                    (faint(theme.accent, if hovered { 1.0 } else { 0.9 }), theme.on_accent)
                } else {
                    (faint(theme.text, if hovered { 0.14 } else { 0.08 }), theme.text)
                };
                self.surface(area, back);
                self.write(text, &self.key, *area, front)?;
            }
            Part::Tab { icon, text, selected } => {
                if hovered && !*selected {
                    self.surface(area, faint(theme.text, 0.06));
                }
                let color = if *selected { theme.accent } else { theme.muted };
                let glyph = Area { left: area.left + 8.0, width: 26.0, ..*area };
                self.write(icon.encode_utf8(&mut [0; 4]), &self.glyph, glyph, color)?;
                let text_area = Area { left: area.left + 44.0, width: area.width - 48.0, ..*area };
                self.write(text, &self.label, text_area, theme.text)?;
            }
            Part::Switch { text, detail, on } => {
                self.surface(area, card);
                self.two_lines(theme, area, area.left + PAD, 70.0, text, detail)?;
                let value = scene.switches.get(text).map_or(f32::from(u8::from(*on)), |motion| motion.value);
                self.toggle(theme, area, value);
            }
            Part::Choice { icon, text, detail, selected } => {
                self.surface(area, if *selected { theme.selection } else { card });
                let glyph = Area { left: area.left + 14.0, width: 34.0, ..*area };
                self.write(icon.encode_utf8(&mut [0; 4]), &self.glyph, glyph, theme.accent)?;
                self.two_lines(theme, area, area.left + 62.0, PAD, text, detail)?;
            }
            Part::Stage(feature) => self.stage(scene, area, *feature, opacity)?,
            Part::Feature { icon, text, detail, selected, on } => {
                // The switch at its end is a part of the same card.
                let whole = Area { width: area.width + 72.0, ..*area };
                self.surface(&whole, if *selected { theme.selection } else { card });
                let glyph = Area { left: area.left + 10.0, width: 34.0, ..*area };
                self.write(
                    icon.encode_utf8(&mut [0; 4]),
                    &self.glyph,
                    glyph,
                    if *on { theme.accent } else { theme.muted },
                )?;
                self.two_lines(theme, area, area.left + 54.0, 4.0, text, detail)?;
            }
            Part::Toggle { text, on } => {
                let value = scene.switches.get(text).map_or(f32::from(u8::from(*on)), |motion| motion.value);
                self.toggle(theme, area, value);
            }
            Part::Tile { icon, text } => {
                self.surface(area, card);
                let glyph = Area { top: area.top + 8.0, height: 36.0, ..*area };
                self.write(icon.encode_utf8(&mut [0; 4]), &self.glyph, glyph, theme.accent)?;
                let layout = self.canvas.layout(text, &self.detail, area.width - 8.0, 24.0)?;
                let left = area.left + (area.width - width(&layout)?) / 2.0;
                self.canvas.text_at(&layout, left, area.top + area.height - 31.0, theme.text);
            }
            Part::LookCard { look, selected } => self.look(theme, area, *look, *selected, card)?,
            Part::Line { text, detail, button } => {
                self.surface(area, card);
                let layout = self.canvas.layout(button, &self.detail, 120.0, area.height)?;
                let size = width(&layout)?;
                let left = area.left + area.width - PAD - size;
                self.canvas.text_at(&layout, left, area.top, theme.accent);
                self.two_lines(theme, area, area.left + PAD, size + 2.0 * PAD, text, detail)?;
            }
            Part::Status { text, busy } => {
                self.surface(area, if hovered { card } else { faint(theme.text, 0.055) });
                let glyph = Area { left: area.left + 10.0, width: 30.0, ..*area };
                self.write(if *busy { "\u{E895}" } else { "\u{E73E}" }, &self.glyph, glyph, theme.accent)?;
                let left = area.left + 50.0;
                self.write(text, &self.label, Area { left, width: area.width - 60.0, ..*area }, theme.text)?;
                if item.action.is_some() && !busy {
                    let layout = self.canvas.layout(tr("Index again"), &self.detail, 120.0, area.height)?;
                    let left = area.left + area.width - PAD - width(&layout)?;
                    self.canvas.text_at(&layout, left, area.top, theme.accent);
                }
                if *busy {
                    // A light that wanders along the bottom, because nobody knows the end before reaching it.
                    let (from, to) = (area.left + 8.0, area.left + area.width - 8.0);
                    let at = (scene.busy / 1.4).fract();
                    let start = from + (to - from + 90.0) * at - 90.0;
                    let (start, end) = (start.max(from), (start + 90.0).min(to));
                    let bottom = area.top + area.height;
                    self.canvas.fill(start, bottom - 3.0, end, bottom - 1.0, 1.0, theme.accent);
                }
            }
            Part::Dots { step, of } => {
                let (size, space) = (7.0, 9.0);
                let total = *of as f32 * size + (*of as f32 - 1.0) * space;
                let mut left = area.left + (area.width - total) / 2.0;
                let top = area.top + (area.height - size) / 2.0;
                for index in 0..*of {
                    let color = if index == *step { theme.accent } else { faint(theme.text, 0.22) };
                    self.canvas.fill(left, top, left + size, top + size, size / 2.0, color);
                    left += size + space;
                }
            }
        }
        if item.action.is_some() && scene.focused == item.action.as_ref() {
            let area =
                Area { left: area.left - 2.0, top: area.top - 2.0, width: area.width + 4.0, height: area.height + 4.0 };
            self.canvas.outline(rect(&area), 10.0, 2.0, theme.text);
        }
        Ok(())
    }

    /// The small Flitbar of the showcase at this moment.
    fn stage(&self, scene: &Scene, area: &Area, feature: Feature, opacity: f32) -> Result<()> {
        const BAR: f32 = 46.0;
        const ROW: f32 = 38.0;
        let theme = scene.theme;
        let (demo, side) = (demo(feature), 40.0);
        let now = demo.at(scene.time);
        self.surface(area, faint(theme.text, 0.035));
        let (left, right, top) = (area.left + side, area.left + area.width - side, area.top + 4.0);
        // It grows with its rows, like the real one.
        let height = BAR + (demo.lines.len() as f32 * ROW + 6.0) * now.rows;
        let own = D2D_RECT_F { left, top, right, bottom: top + height };
        self.canvas.fill(left, top, right, top + height, 8.0, theme.tint);
        self.canvas.outline(own, 8.0, 1.0, faint(theme.text, 0.16));
        self.canvas.magnifier(left + 24.0, top + BAR / 2.0, 7.0, theme.muted);
        let typed: String = tr(demo.query).chars().take(now.typed).collect();
        let (text, color) =
            if typed.is_empty() { (tr(demo.placeholder), theme.muted) } else { (typed.as_str(), theme.text) };
        let line = Area { left: left + 46.0, top, width: right - left - 60.0, height: BAR };
        let end = self.write(text, &self.label, line, color)?;
        let caret = line.left + if typed.is_empty() { 0.0 } else { end + 1.0 };
        self.canvas.fill(caret, top + 14.0, caret + 1.5, top + BAR - 14.0, 0.5, theme.accent);
        if now.rows == 0.0 {
            return Ok(());
        }
        // SAFETY: between `begin` and `end`, and popped below on every way out.
        unsafe { self.canvas.context.PushAxisAlignedClip(&own, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        self.canvas.fade(opacity * now.rows);
        let drawn = demo.lines.iter().enumerate().try_for_each(|(index, line)| {
            let top = top + BAR + 2.0 + index as f32 * ROW;
            if index == 0 {
                self.canvas.fill(left + 5.0, top, right - 5.0, top + ROW - 2.0, 6.0, theme.selection);
            }
            let row = |left, width| Area { left, top, width, height: ROW - 2.0 };
            match line.sign {
                Sign::Glyph(glyph) => {
                    let color = if index == 0 { theme.accent } else { theme.muted };
                    self.write(glyph.encode_utf8(&mut [0; 4]), &self.glyph, row(left + 10.0, 28.0), color)?;
                }
                Sign::Swatch(rgb) => {
                    self.canvas.fill(left + 16.0, top + 10.0, left + 32.0, top + 26.0, 4.0, rgba(rgb, 1.0));
                }
            }
            let detail = self.canvas.layout(tr(line.detail), &self.detail, 180.0, ROW - 2.0)?;
            let end = width(&detail)?;
            let color = if index == 0 { theme.accent } else { theme.muted };
            self.canvas.text_at(&detail, right - 16.0 - end, top, color);
            let title = row(left + 46.0, right - left - 76.0 - end);
            self.write(tr(line.title), &self.label, title, theme.text).map(drop)
        });
        // SAFETY: matches the push above.
        unsafe { self.canvas.context.PopAxisAlignedClip() };
        self.canvas.fade(opacity);
        drawn
    }

    fn two_lines(&self, theme: &Theme, area: &Area, left: f32, end: f32, text: &str, detail: &str) -> Result<()> {
        let width = area.left + area.width - left - end;
        if detail.is_empty() {
            self.write(text, &self.label, Area { left, width, ..*area }, theme.text)?;
            return Ok(());
        }
        let top = area.top + area.height / 2.0;
        self.write(text, &self.label, Area { left, top: top - 21.0, width, height: 20.0 }, theme.text)?;
        self.write(detail, &self.detail, Area { left, top: top + 1.0, width, height: 18.0 }, theme.muted)?;
        Ok(())
    }

    fn toggle(&self, theme: &Theme, area: &Area, on: f32) {
        let (wide, high) = (40.0, 20.0);
        let left = area.left + area.width - PAD - wide;
        let top = area.top + (area.height - high) / 2.0;
        let shape = D2D_RECT_F { left, top, right: left + wide, bottom: top + high };
        if on < 1.0 {
            self.canvas.outline(shape, high / 2.0, 1.2, theme.muted);
        }
        self.canvas.fill(shape.left, shape.top, shape.right, shape.bottom, high / 2.0, faint(theme.accent, on));
        let x = left + 4.0 + on * (wide - 20.0);
        let color = if on > 0.5 { theme.on_accent } else { theme.muted };
        self.canvas.fill(x, top + 4.0, x + 12.0, top + 16.0, 6.0, color);
    }

    fn keys(&self, theme: &Theme, area: &Area, keys: &[String], card: D2D1_COLOR_F, centered: bool) -> Result<()> {
        const SPACE: f32 = 8.0;
        self.surface(area, card);
        let mut boxes = Vec::new();
        for key in keys {
            let size = width(&self.canvas.layout(key, &self.key, 400.0, 34.0)?)?;
            boxes.push((key, (size + 26.0).max(40.0)));
        }
        let total: f32 = boxes.iter().map(|(_, size)| size + SPACE).sum::<f32>() - SPACE;
        let mut left = if centered { area.left + (area.width - total) / 2.0 } else { area.left + PAD };
        let top = area.top + (area.height - 34.0) / 2.0;
        for (key, size) in boxes {
            let shape = Area { left, top, width: size, height: 34.0 };
            self.canvas.fill(left, top, left + size, top + 34.0, 6.0, faint(theme.text, 0.10));
            self.canvas.outline(rect(&shape), 6.0, 1.0, faint(theme.text, 0.22));
            self.write(key, &self.key, shape, theme.text)?;
            left += size + SPACE;
        }
        if !centered {
            let layout = self.canvas.layout(tr("Change"), &self.detail, 120.0, area.height)?;
            let left = area.left + area.width - PAD - width(&layout)?;
            self.canvas.text_at(&layout, left, area.top, theme.accent);
        }
        Ok(())
    }

    /// A small picture of the search window in that look.
    fn look(&self, theme: &Theme, area: &Area, look: Look, selected: bool, card: D2D1_COLOR_F) -> Result<()> {
        self.surface(area, card);
        let own = Theme::solid(look);
        let (left, right, top) = (area.left + 16.0, area.left + area.width - 16.0, area.top + 16.0);
        let bottom = area.top + area.height - 40.0;
        self.canvas.fill(left, top, right, bottom, 6.0, own.tint);
        let rows = if look == Look::Compact { 5 } else { 3 };
        let bar = if look == Look::Compact { 16.0 } else { 22.0 };
        self.canvas.fill(left + 10.0, top + bar / 2.0 - 2.0, left + 62.0, top + bar / 2.0 + 2.0, 2.0, own.text);
        self.canvas.fill(left, top + bar, right, top + bar + 1.0, 0.0, own.line);
        let row = (bottom - top - bar - 6.0) / rows as f32;
        for index in 0..rows {
            let middle = top + bar + 3.0 + row * (index as f32 + 0.5);
            if index == 0 {
                self.canvas.fill(left + 4.0, middle - row / 2.0, right - 4.0, middle + row / 2.0, 3.0, own.selection);
            }
            let color = if index == 0 { own.accent } else { own.muted };
            self.canvas.fill(left + 10.0, middle - 2.5, left + 15.0, middle + 2.5, 1.5, color);
            let end = left + 60.0 - index as f32 * 5.0;
            self.canvas.fill(left + 21.0, middle - 1.5, end, middle + 1.5, 1.5, faint(own.text, 0.7));
        }
        let (name, format) = match look {
            Look::Glass => (tr("Glass"), &self.key),
            Look::Neutral => (tr("Windows colour"), &self.key),
            Look::Compact => (tr("Compact"), &self.key),
        };
        let name_area = Area { top: area.top + area.height - 36.0, height: 30.0, ..*area };
        self.write(name, format, name_area, if selected { theme.accent } else { theme.text })?;
        if selected {
            self.canvas.outline(rect(area), 8.0, 2.0, theme.accent);
        }
        Ok(())
    }
}
