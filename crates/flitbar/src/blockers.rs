//! Who uses a file, so that it cannot be deleted or renamed. The Restart Manager of Windows knows.

use std::time::Duration;

use flitbar_core::language::{fill, tr};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_MORE_DATA, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmConsole, RmEndSession, RmGetList, RmMainWindow, RmOtherWindow,
    RmRegisterResources, RmStartSession, RmUnknownApp,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocker {
    pub id: u32,
    /// Together with the id this never means another process.
    pub since: u64,
    pub name: String,
    /// Services, Explorer and parts of Windows are only shown.
    pub closable: bool,
}

fn check(result: WIN32_ERROR) -> Result<(), String> {
    result.ok().map_err(|error| error.message())
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

pub fn who(paths: &[String]) -> Result<Vec<Blocker>, String> {
    let names: Vec<HSTRING> = paths.iter().map(HSTRING::from).collect();
    let names: Vec<PCWSTR> = names.iter().map(|name| PCWSTR(name.as_ptr())).collect();
    let (mut session, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    // SAFETY: all buffers live through their calls, and the session is ended on every way out.
    unsafe {
        check(RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())))?;
        let list = check(RmRegisterResources(session, Some(&names), None, None)).and_then(|()| list(session));
        let _ = RmEndSession(session);
        let own = std::process::id();
        Ok(list?.iter().filter(|info| info.Process.dwProcessId != own).map(blocker).collect())
    }
}

/// # Safety
/// `session` has to be open.
unsafe fn list(session: u32) -> Result<Vec<RM_PROCESS_INFO>, String> {
    let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
    // The list may grow between two calls.
    for _ in 0..5 {
        let (mut needed, mut count, mut reasons) = (0, infos.len() as u32, 0);
        let buffer = (!infos.is_empty()).then_some(infos.as_mut_ptr());
        // SAFETY: `count` is the length of the buffer.
        let result = unsafe { RmGetList(session, &mut needed, &mut count, buffer, &mut reasons) };
        if result != ERROR_MORE_DATA {
            check(result)?;
            infos.truncate(count as usize);
            return Ok(infos);
        }
        infos.resize(needed as usize + 2, RM_PROCESS_INFO::default());
    }
    Err(tr("Windows cannot tell right now").into())
}

fn blocker(info: &RM_PROCESS_INFO) -> Blocker {
    let end = info.strAppName.iter().position(|&unit| unit == 0).unwrap_or(info.strAppName.len());
    let kinds = [RmMainWindow, RmOtherWindow, RmConsole, RmUnknownApp];
    Blocker {
        id: info.Process.dwProcessId,
        since: ticks(info.Process.ProcessStartTime),
        name: String::from_utf16_lossy(&info.strAppName[..end]),
        closable: kinds.contains(&info.ApplicationType),
    }
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Asks a program to close, as the cross in its corner does. Only one without a window is ended right away.
pub fn close(blocker: &Blocker) -> Result<(), String> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
    // SAFETY: the handle is closed on drop and all out pointers are valid.
    unsafe {
        let process = Process(OpenProcess(access, false, blocker.id).map_err(|error| error.message())?);
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        GetProcessTimes(process.0, created, exited, kernel, user).map_err(|error| error.message())?;
        if ticks(times[0]) != blocker.since {
            return Err(fill("{} is already closed", &[&blocker.name]));
        }
        let mut windows = Windows { process: blocker.id, found: Vec::new() };
        let _ = EnumWindows(Some(collect), LPARAM((&raw mut windows) as isize));
        if windows.found.is_empty() {
            return TerminateProcess(process.0, 1).map_err(|error| error.message());
        }
        for window in windows.found {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        // Windows itself gives console programs five seconds.
        let patience = Duration::from_secs(6).as_millis() as u32;
        if WaitForSingleObject(process.0, patience) == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(fill("{} is still open. It may be asking about unsaved work", &[&blocker.name]))
        }
    }
}

struct Windows {
    process: u32,
    found: Vec<HWND>,
}

extern "system" fn collect(window: HWND, windows: LPARAM) -> BOOL {
    // SAFETY: the pointer comes from `close` and is valid during the enumeration.
    unsafe {
        let windows = &mut *(windows.0 as *mut Windows);
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        if process == windows.process && IsWindowVisible(window).as_bool() {
            windows.found.push(window);
        }
    }
    true.into()
}

#[cfg(test)]
mod tests {
    use std::os::windows::process::CommandExt;

    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    use super::*;

    #[test]
    fn a_program_that_holds_a_file_is_found_and_ended() {
        let path = std::env::temp_dir().join(format!("flitbar-größe-{}.txt", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        let paths = [path.to_str().unwrap().to_owned()];
        assert_eq!(who(&paths).unwrap(), []);
        let script = "$f=[IO.File]::Open($env:FILE,'Open','Read','None'); 'open'; Start-Sleep 60";
        let mut child = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", script])
            .env("FILE", &path)
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        let found = who(&paths).unwrap();
        assert_eq!(found.iter().map(|blocker| blocker.id).collect::<Vec<_>>(), [child.id()]);
        // Another process with the same id is left alone.
        assert!(close(&Blocker { since: 1, ..found[0].clone() }).is_err());
        assert!(child.try_wait().unwrap().is_none());
        let closed = close(&found[0]);
        let _ = child.kill();
        let _ = child.wait();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(closed, Ok(()));
    }
}
