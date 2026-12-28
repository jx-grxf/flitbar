//! Looks for a newer Flitbar on GitHub and installs it. Nothing is sent except the request itself.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use flitbar_core::language::{fill, tr};
use flitbar_core::updates::{Channel, Release, Status, Version, newest};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::core::{HSTRING, PCWSTR, w};

const RELEASES: &str = "https://api.github.com/repos/jx-grxf/flitbar/releases?per_page=30";
const LARGEST_ANSWER: usize = 4 << 20;
/// Far more than Flitbar will ever need.
const LARGEST_INSTALLER: usize = 100 << 20;

static STATUS: Mutex<Status> = Mutex::new(Status::Unknown);

pub fn status() -> Status {
    STATUS.lock().map(|status| status.clone()).unwrap_or_default()
}

fn set(status: Status) {
    if let Ok(mut current) = STATUS.lock() {
        *current = status;
    }
}

pub fn version() -> Version {
    // A test makes sure this can be read.
    env!("CARGO_PKG_VERSION").parse().unwrap_or_else(|()| unreachable!())
}

/// Asks GitHub, so never call this on the UI thread. Gives a release if there is a newer one.
pub fn check(channel: Channel) -> Option<Release> {
    if let Ok(mut status) = STATUS.lock() {
        if matches!(*status, Status::Checking | Status::Loading(..)) {
            return None;
        }
        *status = Status::Checking;
    }
    let found = fetch(RELEASES, LARGEST_ANSWER, &|_| {})
        .and_then(|answer| newest(&String::from_utf8_lossy(&answer), channel, version()));
    set(match &found {
        Ok(Some(release)) => Status::Ready(release.clone()),
        Ok(None) => Status::Newest,
        Err(message) => Status::Failed(message.clone()),
    });
    found.ok().flatten()
}

/// The folder of the installer that brought this Flitbar. The portable one is not touched.
fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|program| program.with_file_name("unins000.exe").exists())
}

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Flitbar").join("update"))
}

/// Downloads the installer, checks it and starts it. It ends this Flitbar and starts the new one.
/// How far it is, or why it failed, is in `status`. Slow, so call it on a thread of its own.
pub fn install() {
    // Only one at a time, also after an impatient second click.
    let release = STATUS.lock().ok().and_then(|mut status| {
        let Status::Ready(release) = &*status else { return None };
        let release = release.clone();
        *status = Status::Loading(release.clone(), 0);
        Some(release)
    });
    let Some(release) = release else { return };
    let result = if is_installed() {
        download(&release, &|percent| set(Status::Loading(release.clone(), percent)))
    } else {
        Err(tr("This is the portable Flitbar. Please download the new one from GitHub").into())
    };
    if let Err(message) = result {
        set(Status::Failed(message));
    }
}

fn download(release: &Release, step: &dyn Fn(usize)) -> Result<(), String> {
    let size = release.size.max(1);
    let bytes = fetch(&release.installer, LARGEST_INSTALLER, &|loaded| step((loaded * 100 / size).min(100)))?;
    if sha256(&bytes) != release.sha256 {
        return Err(tr("The download is damaged and was not installed. Please try again").into());
    }
    let folder = folder().ok_or(tr("There is no folder for the download"))?;
    let installer = folder.join(format!("flitbar-{}-setup.exe", release.version));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&installer, &bytes))
        .map_err(|error| error.to_string())?;
    Command::new(installer)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Removes the installer of the last update. If it still runs, the next start does it.
pub fn clean_up() {
    if let Some(folder) = folder().filter(|folder| folder.exists()) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    let mut hash = [0u8; 32];
    // SAFETY: a constant handle, and SHA-256 fills exactly 32 bytes.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    // An empty text never equals the expected one.
    if status.is_ok() { hash.iter().map(|byte| format!("{byte:02x}")).collect() } else { String::new() }
}

/// A handle of WinHTTP that is closed again.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(handle: *mut core::ffi::c_void) -> Result<Self, String> {
        if handle.is_null() { Err(offline(&windows::core::Error::from_thread())) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// The texts of WinHTTP are not part of the system messages, so the number has to do.
fn offline(error: &windows::core::Error) -> String {
    fill("GitHub cannot be reached ({})", &[&(error.code().0 & 0xFFFF)])
}

/// Loads something over HTTPS. `step` hears how many bytes are there.
fn fetch(address: &str, most: usize, step: &dyn Fn(usize)) -> Result<Vec<u8>, String> {
    let (host, path) = address
        .strip_prefix("https://")
        .and_then(|rest| rest.find('/').map(|at| rest.split_at(at)))
        .ok_or("Not a web address")?;
    let (host, path) = (HSTRING::from(host), HSTRING::from(path));
    let failed = |error| offline(&error);
    // SAFETY: all strings and out pointers live through their calls, handles are closed in reverse order.
    // Windows follows redirects, but never from HTTPS to HTTP.
    unsafe {
        let agent = HSTRING::from(concat!("Flitbar/", env!("CARGO_PKG_VERSION")));
        let session =
            Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000).map_err(failed)?;
        let connection = Handle::new(WinHttpConnect(session.0, &host, 443, 0))?;
        let nothing = PCWSTR::null();
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
            nothing,
            nothing,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failed)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(failed)?;
        let (mut code, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let buffer = Some((&raw mut code).cast());
        WinHttpQueryHeaders(request.0, what, nothing, buffer, &mut size, std::ptr::null_mut()).map_err(failed)?;
        if code != 200 {
            return Err(fill("GitHub answered with error {}. Please try again later", &[&code]));
        }
        let mut bytes = Vec::new();
        let mut part = vec![0u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read).map_err(failed)?;
            if read == 0 {
                return Ok(bytes);
            }
            bytes.extend_from_slice(&part[..read as usize]);
            if bytes.len() > most {
                return Err(tr("GitHub sent more than expected").into());
            }
            step(bytes.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_can_be_compared() {
        assert_eq!(version().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn only_https_is_loaded() {
        assert!(fetch("http://github.com/", 10, &|_| {}).is_err());
    }
}
