//! The kinds of things below the bar. Choosing one searches only there, choosing none searches everywhere.

use serde::{Deserialize, Serialize};

use crate::features::{Feature, Features};
use crate::language::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Filter {
    Apps,
    Files,
    Settings,
    Commands,
    Clipboard,
    Windows,
    Projects,
    Convert,
}

pub const ALL: [Filter; 8] = [
    Filter::Apps,
    Filter::Files,
    Filter::Settings,
    Filter::Commands,
    Filter::Clipboard,
    Filter::Windows,
    Filter::Projects,
    Filter::Convert,
];

impl Filter {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Apps => "\u{E71D}",
            Self::Files => "\u{E8A5}",
            Self::Settings => "\u{E713}",
            Self::Commands => "\u{E945}",
            Self::Clipboard => "\u{E77F}",
            Self::Windows => "\u{E737}",
            Self::Projects => "\u{E943}",
            Self::Convert => "\u{E8EF}",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Apps => tr("Apps"),
            Self::Files => tr("Files"),
            Self::Settings => tr("Settings"),
            Self::Commands => tr("Commands"),
            Self::Clipboard => tr("Copied"),
            Self::Windows => tr("Windows"),
            Self::Projects => tr("Projects"),
            Self::Convert => tr("Convert"),
        }
    }

    /// What is in the empty bar.
    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Apps => tr("Search apps"),
            Self::Files => tr("Search files and folders"),
            Self::Settings => tr("Search Windows settings"),
            Self::Commands => tr("What should happen?"),
            Self::Clipboard => tr("Search what you copied"),
            Self::Windows => tr("Go to an open window"),
            Self::Projects => tr("Search projects"),
            Self::Convert => tr("Calculate or convert, like 10 km in miles"),
        }
    }

    /// Whether there is anything to find with it.
    pub fn is_useful(self, features: &Features, files: bool, projects: bool) -> bool {
        match self {
            Self::Apps | Self::Commands => true,
            Self::Files => files,
            Self::Settings => features.has(Feature::Windows),
            // It offers to switch the history on.
            Self::Clipboard => true,
            Self::Windows => features.has(Feature::Switcher),
            Self::Projects => projects && features.has(Feature::Projects),
            Self::Convert => features.has(Feature::Convert) || features.has(Feature::Calculator),
        }
    }
}

/// The next one with Tab. After the last comes none, which searches everywhere.
pub fn next(shown: &[Filter], current: Option<Filter>, back: bool) -> Option<Filter> {
    let count = shown.len() + 1;
    let at = current.and_then(|current| shown.iter().position(|&filter| filter == current)).map_or(0, |at| at + 1);
    let at = (at + if back { count - 1 } else { 1 }) % count;
    at.checked_sub(1).map(|at| shown[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_round_through_everything() {
        let shown = [Filter::Apps, Filter::Files];
        assert_eq!(next(&shown, None, false), Some(Filter::Apps));
        assert_eq!(next(&shown, Some(Filter::Apps), false), Some(Filter::Files));
        assert_eq!(next(&shown, Some(Filter::Files), false), None);
        assert_eq!(next(&shown, None, true), Some(Filter::Files));
        assert_eq!(next(&[], None, false), None);
    }
}
