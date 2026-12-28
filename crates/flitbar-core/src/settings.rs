use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::features::{Feature, Features};
use crate::filter::{self, Filter};
use crate::language::Language;
use crate::updates::Channel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    /// Glass with the orange accent of the logo.
    #[default]
    Glass,
    /// Glass with the accent colour of Windows.
    Neutral,
    /// Smaller rows and more of them.
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Start {
    /// Only the search bar until something is typed.
    #[default]
    Bar,
    /// The search bar with the most used entries below it.
    Recent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Files {
    pub enabled: bool,
    /// Folder names or full paths that are left out.
    pub exclude: Vec<String>,
    /// Drives the user switched on or off, by volume id. The others follow the default for their kind.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub drives: BTreeMap<String, bool>,
}

impl Default for Files {
    fn default() -> Self {
        // What programs keep for themselves. Nobody searches there, and it is more than half of all files.
        let exclude = [r"C:\Windows", r"C:\ProgramData", "AppData", "node_modules", ".git"];
        Self { enabled: false, exclude: exclude.map(str::to_owned).into(), drives: BTreeMap::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Updates {
    /// Whether Flitbar looks for a newer version once a day.
    pub daily: bool,
    /// Without a choice it is the channel the running version comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<Channel>,
}

impl Default for Updates {
    fn default() -> Self {
        Self { daily: true, channel: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// Whether the welcome was finished or closed.
    pub welcomed: bool,
    pub hotkey: Hotkey,
    pub look: Look,
    pub start: Start,
    /// Kinds that are not shown below the bar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_filters: Vec<Filter>,
    /// Whether there is an icon next to the clock.
    pub tray: bool,
    /// Whether someone was told once about the entry in the right click menu.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub menu_offered: bool,
    /// Program that opens repositories. Without it Flitbar looks for VS Code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// Without a choice it is the one of Windows, if Flitbar knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    pub files: Files,
    pub updates: Updates,
    pub features: Features,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            welcomed: false,
            hotkey: Hotkey { alt: true, ..Hotkey::plain(0x20) },
            look: Look::default(),
            start: Start::default(),
            hidden_filters: Vec::new(),
            tray: true,
            menu_offered: false,
            editor: None,
            files: Files::default(),
            updates: Updates::default(),
            features: Features::default(),
            language: None,
        }
    }
}

impl Settings {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }

    pub fn show_filter(&mut self, filter: Filter, on: bool) {
        self.hidden_filters.retain(|&hidden| hidden != filter);
        if !on {
            self.hidden_filters.push(filter);
        }
    }

    /// Whether there is anything below the bar to choose from.
    pub fn has_filters(&self) -> bool {
        self.features.has(Feature::Filters) && filter::ALL.iter().any(|filter| !self.hidden_filters.contains(filter))
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }
}

/// A global shortcut. `key` is a Windows virtual key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: u16,
}

impl Hotkey {
    const fn plain(key: u16) -> Self {
        Self { ctrl: false, alt: false, shift: false, win: false, key }
    }
}

impl FromStr for Hotkey {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut hotkey = Self::plain(0);
        for part in text.split('+').map(str::trim) {
            let key = match part.to_ascii_lowercase().as_str() {
                "ctrl" => &mut hotkey.ctrl,
                "alt" => &mut hotkey.alt,
                "shift" => &mut hotkey.shift,
                "win" => &mut hotkey.win,
                name => {
                    if hotkey.key != 0 {
                        return Err(format!("'{text}' has more than one key"));
                    }
                    hotkey.key = key_code(name).ok_or_else(|| format!("unknown key '{part}' in '{text}'"))?;
                    continue;
                }
            };
            *key = true;
        }
        if hotkey.key == 0 {
            return Err(format!("'{text}' has no key"));
        }
        // Shift alone would swallow a capital letter or a space in every app.
        if !(hotkey.ctrl || hotkey.alt || hotkey.win) && !(0x70..=0x87).contains(&hotkey.key) {
            return Err(format!("'{text}' needs Ctrl, Alt or Win"));
        }
        Ok(hotkey)
    }
}

fn key_code(name: &str) -> Option<u16> {
    match name.as_bytes() {
        [byte] if byte.is_ascii_alphanumeric() => Some(u16::from(byte.to_ascii_uppercase())),
        b"space" => Some(0x20),
        [b'f', ..] => name[1..].parse().ok().filter(|n| (1..=24).contains(n)).map(|n: u16| 0x6F + n),
        _ => None,
    }
}

impl TryFrom<String> for Hotkey {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Hotkey> for String {
    fn from(hotkey: Hotkey) -> Self {
        hotkey.to_string()
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.win, "Win+")] {
            if held {
                f.write_str(name)?;
            }
        }
        match self.key {
            0x20 => f.write_str("Space"),
            key @ 0x70..=0x87 => write!(f, "F{}", key - 0x6F),
            key => write!(f, "{}", char::from(key as u8)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_can_be_hidden() {
        let mut settings = Settings::default();
        assert!(settings.has_filters() && !settings.to_toml().contains("hidden"));
        settings.show_filter(Filter::Windows, false);
        settings.show_filter(Filter::Windows, false);
        let read = Settings::from_toml(&settings.to_toml()).unwrap();
        assert_eq!(read.hidden_filters, [Filter::Windows]);
        filter::ALL.into_iter().for_each(|filter| settings.show_filter(filter, false));
        assert!(!settings.has_filters());
        settings.show_filter(Filter::Apps, true);
        assert!(settings.has_filters());
    }

    #[test]
    fn hotkeys_survive_a_round_trip() {
        for text in ["Alt+Space", "Ctrl+Shift+K", "Win+S", "F12", "Ctrl+Alt+Shift+Win+7"] {
            assert_eq!(text.parse::<Hotkey>().unwrap().to_string(), text);
        }
        assert_eq!("win + s".parse::<Hotkey>().unwrap().key, u16::from(b'S'));
    }

    #[test]
    fn hotkeys_that_would_break_typing_are_refused() {
        for text in ["", "A", "Shift+Space", "Alt", "Alt+A+B", "Alt+F25", "Alt+ä", "Alt+Banana"] {
            assert!(text.parse::<Hotkey>().is_err(), "{text}");
        }
    }

    #[test]
    fn missing_settings_get_their_default() {
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
        let settings = Settings::from_toml("look = \"compact\"").unwrap();
        assert_eq!((settings.look, settings.hotkey.to_string().as_str()), (Look::Compact, "Alt+Space"));
        assert_eq!(Settings::from_toml(&settings.to_toml()).unwrap(), settings);
    }

    #[test]
    fn drives_and_exclusions_survive_a_round_trip() {
        let mut settings = Settings { editor: Some(r"C:\vim.exe".into()), ..Settings::default() };
        settings.files.enabled = true;
        settings.files.drives.insert("1b5a".into(), false);
        settings.files.exclude.push(r"D:\Old stuff".into());
        assert_eq!(Settings::from_toml(&settings.to_toml()).unwrap(), settings);
    }

    #[test]
    fn a_mistake_is_reported() {
        assert!(Settings::from_toml("hotkey = \"Alt+Banana\"").unwrap_err().contains("Banana"));
    }
}
