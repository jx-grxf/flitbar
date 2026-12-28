//! What people often need from Windows itself: pages of its settings, dark mode, and the power button.

use std::os::windows::process::CommandExt;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{PCWSTR, w};

use crate::open;
use crate::theme::is_dark;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// An address the shell opens.
    Page(&'static str),
    DarkMode,
    EmptyBin,
    Lock,
    Sleep,
    Restart,
    ShutDown,
}

/// Name, other words people try, in English and German, a character of Segoe Fluent Icons, and what it does.
pub const TASKS: [(&str, &str, char, Task); 32] = [
    ("Bluetooth", "Geräte verbinden Kopfhörer", '\u{E702}', Task::Page("ms-settings:bluetooth")),
    ("Wi-Fi", "WLAN Wifi Internet", '\u{E701}', Task::Page("ms-settings:network-wifi")),
    ("Network", "Netzwerk Ethernet LAN IP", '\u{E774}', Task::Page("ms-settings:network-status")),
    ("VPN", "", '\u{E705}', Task::Page("ms-settings:network-vpn")),
    ("Sound", "Ton Lautsprecher Audio Lautstärke", '\u{E767}', Task::Page("ms-settings:sound")),
    ("Display", "Bildschirm Monitor Auflösung Hertz", '\u{E7F4}', Task::Page("ms-settings:display")),
    ("Night light", "Nachtmodus Blaulicht", '\u{E708}', Task::Page("ms-settings:nightlight")),
    ("Notifications", "Benachrichtigungen Nicht stören", '\u{EA8F}', Task::Page("ms-settings:notifications")),
    ("Power and battery", "Energie Akku Standby", '\u{E7E8}', Task::Page("ms-settings:powersleep")),
    ("Storage", "Speicher Festplatte voll", '\u{EDA2}', Task::Page("ms-settings:storagesense")),
    ("Installed apps", "Programme deinstallieren uninstall", '\u{E71D}', Task::Page("ms-settings:appsfeatures")),
    ("Startup apps", "Autostart Programme", '\u{E71D}', Task::Page("ms-settings:startupapps")),
    ("Default apps", "Standard Apps Browser", '\u{E71D}', Task::Page("ms-settings:defaultapps")),
    ("Windows Update", "Aktualisieren Updates suchen", '\u{E895}', Task::Page("ms-settings:windowsupdate")),
    ("Wallpaper", "Hintergrundbild Desktop", '\u{E790}', Task::Page("ms-settings:personalization-background")),
    ("Colours", "Farben Akzentfarbe colors", '\u{E790}', Task::Page("ms-settings:personalization-colors")),
    ("Mouse", "Maus Zeiger Geschwindigkeit", '\u{E962}', Task::Page("ms-settings:mousetouchpad")),
    ("Language and keyboard", "Sprache Tastatur", '\u{E765}', Task::Page("ms-settings:regionlanguage")),
    ("Printers", "Drucker Scanner", '\u{E749}', Task::Page("ms-settings:printers")),
    ("Date and time", "Datum Uhrzeit", '\u{E823}', Task::Page("ms-settings:dateandtime")),
    ("Microphone access", "Mikrofon Zugriff", '\u{E720}', Task::Page("ms-settings:privacy-microphone")),
    ("Camera access", "Kamera Zugriff Webcam", '\u{E722}', Task::Page("ms-settings:privacy-webcam")),
    ("Sign-in options", "Anmeldung PIN Passwort", '\u{E8D7}', Task::Page("ms-settings:signinoptions")),
    ("Windows Security", "Sicherheit Defender Virenschutz", '\u{EA18}', Task::Page("windowsdefender:")),
    ("Game Mode", "Spielmodus", '\u{E7FC}', Task::Page("ms-settings:gaming-gamemode")),
    ("About this PC", "Info RAM Prozessor Gerätename", '\u{E946}', Task::Page("ms-settings:about")),
    ("Switch dark mode", "Dunkelmodus Dunkel Hell light mode", '\u{E7A1}', Task::DarkMode),
    ("Empty Recycle Bin", "Papierkorb leeren", '\u{E74D}', Task::EmptyBin),
    ("Lock", "Sperren Bildschirm sperren", '\u{E72E}', Task::Lock),
    ("Sleep", "Energie sparen Schlafen Ruhezustand", '\u{E708}', Task::Sleep),
    ("Restart", "Neustart Neu starten reboot", '\u{E777}', Task::Restart),
    ("Shut down", "Herunterfahren Ausschalten", '\u{E7E8}', Task::ShutDown),
];

impl Task {
    /// Whether pressing Enter once is too easy. The Recycle Bin asks by itself.
    pub fn needs_confirmation(self) -> bool {
        matches!(self, Self::Restart | Self::ShutDown)
    }

    /// May block, so call it off the UI thread.
    pub fn run(self) -> Result<(), String> {
        let message = |error: windows::core::Error| error.message();
        match self {
            Self::Page(address) => open::shell(address, false),
            Self::DarkMode => switch_dark_mode(),
            Self::EmptyBin => {
                // SAFETY: no pointers are passed. Windows shows its own question first.
                // An empty bin and a "No" both come as an error.
                let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) };
                Ok(())
            }
            // SAFETY: no pointers involved.
            Self::Lock => unsafe { LockWorkStation() }.map_err(message),
            Self::Sleep => {
                // SAFETY: no pointers involved.
                let asleep = unsafe { SetSuspendState(0, 0, 0) } != 0;
                if asleep { Ok(()) } else { Err(message(windows::core::Error::from_thread())) }
            }
            Self::Restart => shutdown("/r"),
            Self::ShutDown => shutdown("/s"),
        }
    }
}

/// Without `/f`, so apps can still ask about unsaved work.
fn shutdown(how: &str) -> Result<(), String> {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    std::process::Command::new(format!(r"{windows}\System32\shutdown.exe"))
        .args([how, "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

fn switch_dark_mode() -> Result<(), String> {
    const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let light = u32::from(is_dark());
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let value = Some((&raw const light).cast());
        // SAFETY: the value is 4 bytes long.
        let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD.0, value, 4) };
        result.ok().map_err(|error| error.message())?;
    }
    let what = w!("ImmersiveColorSet");
    // SAFETY: the string is constant. Programs that hang are skipped.
    unsafe {
        let what = LPARAM(what.as_ptr() as isize);
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), what, SMTO_ABORTIFHUNG, 200, None);
    }
    Ok(())
}
