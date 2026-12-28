//! Settings and history on disk.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flitbar_core::history::History;
use flitbar_core::settings::Settings;

const HEADER: &str = "\
# Flitbar settings. Changes apply the next time you open Flitbar.
# hotkey: for example \"Alt+Space\", \"Ctrl+Shift+K\" or \"Win+F2\"
# look:   \"glass\", \"neutral\" or \"compact\"
# start:  \"bar\" or \"recent\"
# editor: path of the program that opens repositories, VS Code if left out
# files:  exclude takes folder names like \"node_modules\" and full paths like 'D:\\Old'

";

#[derive(Clone)]
pub struct Store {
    pub settings: PathBuf,
    history: PathBuf,
    /// Folder of the saved file indexes.
    pub index: PathBuf,
}

impl Store {
    pub fn new() -> Option<Self> {
        let folder = |variable| Some(PathBuf::from(std::env::var_os(variable)?).join("Flitbar"));
        Some(Self {
            settings: folder("APPDATA")?.join("settings.toml"),
            history: folder("LOCALAPPDATA")?.join("history.json"),
            index: folder("LOCALAPPDATA")?.join("index"),
        })
    }

    /// The defaults if there is no file yet, a message if there is one with a mistake.
    pub fn load_settings(&self) -> Result<Settings, String> {
        match std::fs::read_to_string(&self.settings) {
            Ok(text) => Settings::from_toml(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        replace(&self.settings, &format!("{HEADER}{}", settings.to_toml()))
    }

    pub fn settings_changed(&self) -> Option<SystemTime> {
        self.settings.metadata().and_then(|metadata| metadata.modified()).ok()
    }

    pub fn load_history(&self) -> History {
        std::fs::read_to_string(&self.history).map(|text| History::from_json(&text)).unwrap_or_default()
    }

    pub fn save_history(&self, history: &History) -> io::Result<()> {
        replace(&self.history, &history.to_json())
    }
}

/// Writes next to the file and swaps, so a crash never leaves half a file.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("new");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}
