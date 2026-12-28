//! Everything Flitbar can do besides opening apps, each with a switch of its own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Feature {
    Filters,
    Tools,
    Shelf,
    Preview,
    Blockers,
    Clipboard,
    Switcher,
    Windows,
    Calculator,
    Web,
    Projects,
    Ports,
    Convert,
}

pub const ALL: [Feature; 13] = [
    Feature::Filters,
    Feature::Tools,
    Feature::Shelf,
    Feature::Preview,
    Feature::Blockers,
    Feature::Clipboard,
    Feature::Switcher,
    Feature::Windows,
    Feature::Calculator,
    Feature::Web,
    Feature::Projects,
    Feature::Ports,
    Feature::Convert,
];

/// What someone switched on or off. Everything else follows its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Features(BTreeMap<Feature, bool>);

impl Features {
    pub fn has(&self, feature: Feature) -> bool {
        // Remembering what was copied is nothing to do without asking.
        self.0.get(&feature).copied().unwrap_or(feature != Feature::Clipboard)
    }

    pub fn set(&mut self, feature: Feature, on: bool) {
        self.0.insert(feature, on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_clipboard_has_to_be_switched_on() {
        let mut features = Features::default();
        let off: Vec<Feature> = ALL.into_iter().filter(|&feature| !features.has(feature)).collect();
        assert_eq!(off, [Feature::Clipboard]);
        features.set(Feature::Clipboard, true);
        features.set(Feature::Web, false);
        assert!(features.has(Feature::Clipboard) && !features.has(Feature::Web));
    }
}
