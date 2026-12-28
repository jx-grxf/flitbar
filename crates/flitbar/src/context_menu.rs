//! The entry in the right click menu of Explorer.
//!
//! Explorer hands all selected files over at once, through a COM object of the running Flitbar. A plain command would
//! start one Flitbar for each file. Only two keys of the current user are written, and both belong to Flitbar.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::Mutex;

use flitbar_core::language::tr;
use flitbar_core::tools::Item;
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, HWND, LPARAM, POINTL, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoRegisterClassObject, CoRevokeClassObject, IClassFactory, IClassFactory_Impl, IDataObject,
    REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, IDropTarget, IDropTarget_Impl, OleInitialize};
use windows::Win32::System::Registry::REG_SZ;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{BOOL, GUID, IUnknown, Interface, PCWSTR, Ref, Result, implement, w};

use crate::card;
use crate::window::GIVEN;
use crate::windows_search::{forget, set_text, text};

/// Files and folders, but no drives.
const ENTRY: PCWSTR = w!(r"Software\Classes\AllFilesystemObjects\shell\Flitbar");
const TARGET: PCWSTR = w!(r"Software\Classes\AllFilesystemObjects\shell\Flitbar\DropTarget");
const CLASS: PCWSTR = w!(r"Software\Classes\CLSID\{B5A0B0C4-3B0E-4B7E-9C55-6C1D0B6E8F27}");
const SERVER: PCWSTR = w!(r"Software\Classes\CLSID\{B5A0B0C4-3B0E-4B7E-9C55-6C1D0B6E8F27}\LocalServer32");
const ID: GUID = GUID::from_u128(0xB5A0B0C4_3B0E_4B7E_9C55_6C1D0B6E8F27);
const ID_TEXT: &str = "{B5A0B0C4-3B0E-4B7E-9C55-6C1D0B6E8F27}";
const TITLE: PCWSTR = w!("MUIVerb");

thread_local! {
    static REGISTERED: Cell<Option<u32>> = const { Cell::new(None) };
}

/// What Explorer gave, until the window takes it.
static FILES: Mutex<Vec<Item>> = Mutex::new(Vec::new());

pub fn is_on() -> bool {
    text(TARGET, w!("Clsid")).is_some()
}

/// Call this on the thread of the search window.
pub fn set(window: HWND, on: bool) -> std::result::Result<(), String> {
    if !on {
        stop();
        return remove();
    }
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let program = format!("\"{}\"", program.display());
    set_text(CLASS, PCWSTR::null(), "Flitbar", REG_SZ)?;
    set_text(SERVER, PCWSTR::null(), &program, REG_SZ)?;
    name()?;
    set_text(ENTRY, w!("Icon"), &program, REG_SZ)?;
    // Without this the entry is missing when more than 15 files are selected.
    set_text(ENTRY, w!("MultiSelectModel"), "Player", REG_SZ)?;
    // Last, because this is what makes it count as switched on.
    set_text(TARGET, w!("Clsid"), ID_TEXT, REG_SZ)?;
    start(window).map_err(|error| error.message())
}

/// Takes everything out again.
pub fn remove() -> std::result::Result<(), String> {
    forget(ENTRY).and(forget(CLASS))
}

fn name() -> std::result::Result<(), String> {
    set_text(ENTRY, TITLE, tr("With Flitbar \u{2026}"), REG_SZ)
}

/// The entry follows the language of Flitbar.
pub fn follow_language() {
    if is_on() && text(ENTRY, TITLE).is_none_or(|(title, _)| title != tr("With Flitbar \u{2026}")) {
        let _ = name();
    }
}

/// Answers Explorer from now on, if the entry is there. Does nothing the second time.
pub fn start(window: HWND) -> Result<()> {
    if REGISTERED.get().is_some() || !is_on() {
        return Ok(());
    }
    // SAFETY: this thread runs a message loop until it ends, `stop` revokes the object before.
    unsafe {
        OleInitialize(None)?;
        let factory: IClassFactory = Factory(window.0 as isize).into();
        REGISTERED.set(Some(CoRegisterClassObject(&ID, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)?));
    }
    Ok(())
}

pub fn stop() {
    if let Some(number) = REGISTERED.take() {
        // SAFETY: the number comes from `CoRegisterClassObject` on this thread.
        let _ = unsafe { CoRevokeClassObject(number) };
    }
}

pub fn take() -> Vec<Item> {
    FILES.lock().map(|mut files| std::mem::take(&mut *files)).unwrap_or_default()
}

#[implement(IClassFactory)]
struct Factory(isize);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, id: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let target: IDropTarget = Target(self.0).into();
        // SAFETY: COM passes valid pointers.
        unsafe { target.query(id, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Explorer drops the selection here when someone chooses the entry.
#[implement(IDropTarget)]
struct Target(isize);

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        _data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: COM passes a valid pointer.
        unsafe { *effect = DROPEFFECT_COPY };
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: COM passes a valid pointer.
        unsafe { *effect = DROPEFFECT_COPY };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let items = card::files(data.ok()?);
        if let Ok(mut files) = FILES.lock() {
            *files = items;
        }
        // The window may be in the middle of something, so it takes them when it is ready.
        // SAFETY: COM passes a valid pointer, and posting to a window that is gone fails without side effects.
        unsafe {
            *effect = DROPEFFECT_COPY;
            PostMessageW(Some(HWND(self.0 as _)), GIVEN, WPARAM(0), LPARAM(0))
        }
    }
}
