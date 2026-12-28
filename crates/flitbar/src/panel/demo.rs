//! The showcase: a small Flitbar that types and answers by itself, one scene per feature.

use flitbar_core::features::{ALL, Feature};
use flitbar_core::language::tr;

pub enum Sign {
    Glyph(char),
    Swatch(u32),
}

pub struct Line {
    pub sign: Sign,
    pub title: &'static str,
    pub detail: &'static str,
}

pub struct Demo {
    pub icon: char,
    pub name: &'static str,
    pub detail: &'static str,
    /// What is in the bar while nothing is typed.
    pub placeholder: &'static str,
    pub query: &'static str,
    pub lines: &'static [Line],
}

const fn line(glyph: char, title: &'static str, detail: &'static str) -> Line {
    Line { sign: Sign::Glyph(glyph), title, detail }
}

const SEARCH: &str = "Search apps, projects and files";

pub fn demo(feature: Feature) -> Demo {
    let scene = |icon, name, detail, query, lines| Demo { icon, name, detail, placeholder: SEARCH, query, lines };
    match feature {
        Feature::Filters => scene(
            '\u{E71C}',
            "Kinds below the bar",
            "Tab or a click searches only apps, files, settings and more",
            "",
            const {
                &[
                    line('\u{E71D}', "Apps", "Only programs"),
                    line('\u{E8A5}', "Files", "Only files and folders"),
                    line('\u{E713}', "Settings", "Windows settings"),
                ]
            },
        ),
        Feature::Tools => Demo {
            placeholder: "What to do with holiday.heic?",
            ..scene(
                '\u{E73F}',
                "Tools for selected files",
                "Smaller pictures, JPG, PNG, PDF, ZIP and extract",
                "",
                const {
                    &[
                        line('\u{E73F}', "Make smaller", "Create"),
                        line('\u{E8B9}', "Convert to JPG", "Opens everywhere"),
                        line('\u{EA90}', "Save as PDF", "One page per picture"),
                    ]
                },
            )
        },
        Feature::Shelf => scene(
            '\u{E7B8}',
            "Shelf",
            "Collect files, then drag them out anywhere",
            "shelf",
            const {
                &[
                    line('\u{E7B8}', "Put on shelf", "Keep"),
                    line('\u{E8A5}', "report.pdf", "On the shelf"),
                    line('\u{E8B9}', "holiday.jpg", "On the shelf"),
                ]
            },
        ),
        Feature::Preview => scene(
            '\u{E890}',
            "Preview",
            "The right arrow key shows a picture, a PDF or text",
            "holiday",
            const {
                &[
                    line('\u{E8B9}', "holiday.jpg", "\u{2192} shows it"),
                    line('\u{E8A5}', "holiday list.txt", "~\\Documents"),
                ]
            },
        ),
        Feature::Blockers => scene(
            '\u{E72E}',
            "Who uses this file?",
            "Finds the program when a file cannot be deleted",
            "who uses",
            const { &[line('\u{E72E}', "Who uses this?", "Look"), line('\u{E8A5}', "Microsoft Word", "Uses it, close it")] },
        ),
        Feature::Clipboard => scene(
            '\u{E77F}',
            "Clipboard history",
            "Text, files, pictures. Until Flitbar ends, never on the disk",
            "clip",
            const {
                &[
                    line('\u{E77F}', "See you at eight!", "Paste"),
                    line('\u{E774}', "https://github.com/jx-grxf/flitbar", "Link"),
                    line('\u{E8B9}', "holiday.jpg", "~\\Pictures"),
                ]
            },
        ),
        Feature::Switcher => scene(
            '\u{E737}',
            "Open windows",
            "Go to a window, or put it left with Ctrl and right with Shift",
            "fire",
            const { &[line('\u{E737}', "Flitbar on GitHub", "Window of firefox"), line('\u{E71D}', "Firefox", "App")] },
        ),
        Feature::Windows => scene(
            '\u{E713}',
            "Windows settings",
            "Bluetooth, sound, dark mode, lock, restart and more",
            "blue",
            const { &[line('\u{E702}', "Bluetooth", "Open"), line('\u{E708}', "Night light", "Windows settings")] },
        ),
        Feature::Calculator => scene(
            '\u{E8EF}',
            "Calculator",
            "Just type. Enter copies the result",
            "(3,5+2)*12",
            const { &[line('\u{E8EF}', "66", "Copy")] },
        ),
        Feature::Web => scene(
            '\u{E774}',
            "Web search",
            "Always the last row, never in the way",
            "weather vienna",
            const { &[line('\u{E774}', "Search the web for \u{201C}weather vienna\u{201D}", "Open browser")] },
        ),
        Feature::Projects => scene(
            '\u{E943}',
            "Projects",
            "Git repositories with their branch. run starts one",
            "run flit",
            const { &[line('\u{E768}', "Start flitbar", "cargo run"), line('\u{E943}', "flitbar", "main, 2 changed")] },
        ),
        Feature::Ports => scene(
            '\u{E968}',
            "Ports",
            "Type a colon and a number to see who holds it",
            ":3000",
            const { &[line('\u{E968}', "3000   node.exe", "End process")] },
        ),
        Feature::Convert => scene(
            '\u{E790}',
            "Colours and conversions",
            "10 km in miles, #ff8a45, uuid, b64, url, json, sha256",
            "#ff8a45",
            const {
                &[
                    Line { sign: Sign::Swatch(0xFF8A45), title: "#FF8A45", detail: "Hex" },
                    Line { sign: Sign::Swatch(0xFF8A45), title: "rgb(255, 138, 69)", detail: "RGB" },
                    Line { sign: Sign::Swatch(0xFF8A45), title: "hsl(22, 100%, 64%)", detail: "HSL" },
                ]
            },
        ),
    }
}

// Seconds.
const BEFORE: f32 = 0.5;
const PER_LETTER: f32 = 0.085;
const APPEAR: f32 = 0.45;
const HOLD: f32 = 2.4;

/// What the showcase looks like at one moment.
pub struct Moment {
    pub typed: usize,
    /// How far the rows are there, from 0 to 1.
    pub rows: f32,
}

impl Demo {
    fn typed_at(&self) -> f32 {
        BEFORE + tr(self.query).chars().count() as f32 * PER_LETTER
    }

    pub fn length(&self) -> f32 {
        self.typed_at() + APPEAR + HOLD
    }

    pub fn at(&self, time: f32) -> Moment {
        let typed = ((time - BEFORE) / PER_LETTER).max(0.0) as usize;
        let rows = ((time - self.typed_at()) / APPEAR).clamp(0.0, 1.0);
        Moment { typed: typed.min(tr(self.query).chars().count()), rows: 1.0 - (1.0 - rows).powi(3) }
    }

    /// Whether anything changes at that time, so the rest needs no drawing.
    pub fn moves(&self, time: f32) -> bool {
        time <= self.typed_at() + APPEAR + 0.05
    }
}

pub fn next(feature: Feature) -> Feature {
    let at = ALL.iter().position(|&known| known == feature).unwrap_or(0);
    ALL[(at + 1) % ALL.len()]
}

#[cfg(test)]
mod tests {
    use flitbar_core::language;

    use super::*;

    #[test]
    fn every_scene_types_everything_and_then_rests() {
        for feature in ALL {
            let demo = demo(feature);
            let end = demo.at(demo.length());
            assert_eq!((end.typed, end.rows), (demo.query.chars().count(), 1.0));
            assert_eq!((demo.at(0.0).typed, demo.at(0.0).rows), (0, 0.0));
            assert!(demo.moves(0.0) && !demo.moves(demo.length()));
            assert!((1..=3).contains(&demo.lines.len()));
        }
    }

    #[test]
    fn every_scene_is_translated() {
        for feature in ALL {
            let demo = demo(feature);
            let lines = demo.lines.iter().flat_map(|line| [line.title, line.detail]);
            let texts = [demo.name, demo.detail, demo.placeholder, demo.query].into_iter().chain(lines);
            // Colours are the same everywhere.
            let texts = texts.filter(|text| !text.is_empty() && feature != Feature::Convert);
            let missing: Vec<_> = texts.filter(|text| language::german(text).is_none()).collect();
            assert_eq!(missing, Vec::<&str>::new());
        }
    }

    #[test]
    fn the_show_goes_through_all_features() {
        let mut feature = ALL[0];
        for expected in ALL.iter().skip(1).chain([&ALL[0]]) {
            feature = next(feature);
            assert_eq!(feature, *expected);
        }
    }
}
