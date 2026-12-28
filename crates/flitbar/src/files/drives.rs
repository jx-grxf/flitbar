//! Which drives there are and whether they can be unplugged.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    StorageDeviceProperty,
};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::core::HSTRING;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Stays the same when the letter changes.
    pub id: String,
    /// For example `C:\`.
    pub root: String,
    pub label: String,
    /// USB sticks, external disks and memory cards.
    pub removable: bool,
}

/// Local drives with a file system. Network drives are left out: reading them can block for minutes.
pub fn all() -> Vec<Drive> {
    // SAFETY: no pointers involved.
    let present = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|bit| present >> bit & 1 == 1).filter_map(|bit| drive(char::from(b'A' + bit))).collect()
}

fn drive(letter: char) -> Option<Drive> {
    let root = format!("{letter}:\\");
    let path = HSTRING::from(&root);
    // SAFETY: `path` lives through the call.
    let kind = unsafe { GetDriveTypeW(&path) };
    if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
        return None;
    }
    let (mut id, mut label) = ([0; 64], [0; 64]);
    // SAFETY: both buffers live through the calls, which get their length. An empty card reader fails here.
    unsafe {
        GetVolumeInformationW(&path, Some(&mut label), None, None, None, None).ok()?;
        GetVolumeNameForVolumeMountPointW(&path, &mut id).ok()?;
    }
    let text = |buffer: &[u16]| {
        String::from_utf16_lossy(&buffer[..buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len())])
    };
    // `\\?\Volume{guid}\`
    let id = text(&id).split(['{', '}']).nth(1)?.to_owned();
    Some(Drive { id, root, label: text(&label), removable: kind == DRIVE_REMOVABLE || on_external_bus(letter) })
}

/// External hard disks call themselves fixed, only the bus tells.
fn on_external_bus(letter: char) -> bool {
    let path = HSTRING::from(format!(r"\\.\{letter}:"));
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    // The descriptor is followed by strings we do not need. u64 keeps it aligned.
    let mut answer = [0u64; 128];
    let mut size = 0;
    // SAFETY: the handle is opened without access rights and closed once, both buffers live through the call
    // and go with their size.
    let asked = unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let Ok(device) =
            CreateFileW(&path, 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None::<HANDLE>)
        else {
            return false;
        };
        let asked = DeviceIoControl(
            device,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of_val(&query) as u32,
            Some(answer.as_mut_ptr().cast()),
            size_of_val(&answer) as u32,
            Some(&mut size),
            None,
        );
        let _ = CloseHandle(device);
        asked
    };
    if asked.is_err() || (size as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return false;
    }
    // SAFETY: Windows filled in at least a whole descriptor, and the buffer is aligned for it.
    let bus = unsafe { (*answer.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()).BusType };
    [BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&bus)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_drive_is_there_and_fixed() {
        let system = format!("{}\\", std::env::var("SystemDrive").unwrap());
        let drives = super::all();
        let drive = drives.iter().find(|drive| drive.root == system).unwrap();
        assert!(!drive.removable);
        assert_eq!(drive.id.len(), 36);
    }
}
