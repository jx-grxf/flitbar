use std::collections::BTreeSet;

use flitbar_core::language::fill;
use windows::Win32::Foundation::{CloseHandle, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

/// Listening TCP ports with the id of the process that holds them.
pub fn listening() -> BTreeSet<(u16, u32)> {
    let mut ports = BTreeSet::new();
    if let Some(bytes) = table(AF_INET.0) {
        for row in rows::<MIB_TCPROW_OWNER_PID>(&bytes) {
            ports.insert((u16::from_be(row.dwLocalPort as u16), row.dwOwningPid));
        }
    }
    if let Some(bytes) = table(AF_INET6.0) {
        for row in rows::<MIB_TCP6ROW_OWNER_PID>(&bytes) {
            ports.insert((u16::from_be(row.dwLocalPort as u16), row.dwOwningPid));
        }
    }
    ports
}

fn table(family: u16) -> Option<Vec<u8>> {
    let mut size = 0u32;
    // The table can grow between asking for its size and reading it, so try a few times.
    for _ in 0..4 {
        let mut bytes = vec![0u8; size as usize];
        let target = (size > 0).then(|| bytes.as_mut_ptr().cast());
        // SAFETY: `target` points to `size` writable bytes, or is absent while the size is asked for.
        let result =
            unsafe { GetExtendedTcpTable(target, &mut size, false, family.into(), TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if result == NO_ERROR.0 && target.is_some() {
            return Some(bytes);
        }
    }
    None
}

/// Rows behind the leading count. Reads unaligned and never past the buffer.
fn rows<T: Copy>(bytes: &[u8]) -> impl Iterator<Item = T> + '_ {
    let count = bytes.first_chunk::<4>().map_or(0, |count| u32::from_ne_bytes(*count) as usize);
    bytes.get(4..).unwrap_or_default().chunks_exact(size_of::<T>()).take(count).map(|row| {
        // SAFETY: the chunk is exactly as long as `T`, and `T` is one of the plain integer rows above.
        unsafe { row.as_ptr().cast::<T>().read_unaligned() }
    })
}

struct Process(HANDLE);

impl Process {
    fn open(id: u32, access: PROCESS_ACCESS_RIGHTS) -> windows::core::Result<Self> {
        // SAFETY: no pointers involved, the handle is closed on drop.
        unsafe { OpenProcess(access, false, id) }.map(Self)
    }

    fn path(&self) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        // SAFETY: `length` is the size of `buffer` in characters.
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) }
            .ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle came from `OpenProcess` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn process_path(id: u32) -> Option<String> {
    Process::open(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?.path()
}

/// Ends the process if it still holds the port, so a reused process id never hits a bystander.
pub fn end_owner(port: u16, id: u32) -> Result<(), String> {
    let process = Process::open(id, PROCESS_TERMINATE).map_err(|error| error.message())?;
    if !listening().contains(&(port, id)) {
        return Err(fill("Port {} is already free", &[&port]));
    }
    // SAFETY: the handle is open with the right to terminate.
    unsafe { TerminateProcess(process.0, 1) }.map_err(|error| error.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_our_own_listeners() {
        for address in ["127.0.0.1:0", "[::1]:0"] {
            let listener = std::net::TcpListener::bind(address).unwrap();
            let port = listener.local_addr().unwrap().port();
            assert!(listening().contains(&(port, std::process::id())), "{address}");
        }
        assert!(process_path(std::process::id()).unwrap().ends_with(".exe"));
    }

    #[test]
    fn a_freed_port_ends_nobody() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(end_owner(port, std::process::id()).is_err());
    }
}
