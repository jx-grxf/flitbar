//! What Windows puts into the taskbar when someone pins the window: a search button, not the settings.

use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand, PKEY_AppUserModel_RelaunchDisplayNameResource,
    PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::core::Result;

/// Keeps the pinned button and the window together. Never change it, or pinned buttons stop matching.
const ID: &str = "Flitbar.Search";

pub fn describe(window: HWND) {
    let Ok(program) = std::env::current_exe() else { return };
    let program = program.display();
    // Without this Windows pins the program with its own icon, which works as well.
    let _ = set(
        window,
        &[
            (PKEY_AppUserModel_RelaunchCommand, format!("\"{program}\"").as_str().into()),
            (PKEY_AppUserModel_RelaunchDisplayNameResource, "Flitbar".into()),
            // The number `build.rs` gives the magnifier.
            (PKEY_AppUserModel_RelaunchIconResource, format!("{program},-2").as_str().into()),
            // Last, the others only count together with it.
            (PKEY_AppUserModel_ID, ID.into()),
        ],
    );
}

/// Windows wants the properties gone before the window is.
pub fn forget(window: HWND) {
    let keys = [
        PKEY_AppUserModel_RelaunchCommand,
        PKEY_AppUserModel_RelaunchDisplayNameResource,
        PKEY_AppUserModel_RelaunchIconResource,
        PKEY_AppUserModel_ID,
    ];
    let _ = set(window, &keys.map(|key| (key, PROPVARIANT::default())));
}

fn set(window: HWND, values: &[(PROPERTYKEY, PROPVARIANT)]) -> Result<()> {
    // SAFETY: our own window, and every key and value lives through its call.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window)?;
        for (key, value) in values {
            store.SetValue(key, value)?;
        }
        store.Commit()
    }
}
