//! `flitbar --bench`: presses a real hotkey and waits until the desktop has composed the window.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use flitbar_core::settings::Hotkey;
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL,
    VK_F24, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CHAR};

use crate::window::{Event, HIDE, run};

const ROUNDS: usize = 30;

pub fn bench() -> windows::core::Result<()> {
    let hotkey = Hotkey { ctrl: true, alt: true, shift: true, win: false, key: VK_F24.0 };
    let (sender, events) = channel();
    run(Some((hotkey, sender, Box::new(move |window| drive(window, events)))))
}

fn drive(window: isize, events: Receiver<Event>) {
    // Apps and icons load first and would blur the numbers.
    std::thread::sleep(Duration::from_secs(8));
    let post = |message, value| {
        // SAFETY: posting plain values to our own window.
        let _ = unsafe { PostMessageW(Some(HWND(window as _)), message, WPARAM(value), LPARAM(0)) };
    };
    let (mut shown, mut typed) = (Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        let pressed = Instant::now();
        press();
        if let Ok(Event::Shown(at)) = events.recv_timeout(Duration::from_secs(1)) {
            shown.push(at - pressed);
        }
        for character in ["code", "term", "note"][round % 3].chars() {
            post(WM_CHAR, character as usize);
            if let Ok(Event::Typed(time)) = events.recv_timeout(Duration::from_secs(1)) {
                typed.push(time);
            }
        }
        post(HIDE, 0);
        // An uneven pause, so the key does not always hit the same moment between two frames.
        std::thread::sleep(Duration::from_millis(40 + (round as u64 * 7) % 17));
    }
    report("Key to composed window", &mut shown);
    report("Keystroke to drawn results", &mut typed);
    std::thread::sleep(Duration::from_secs(2));
    let (before, started) = (cpu_time(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    let used = cpu_time().saturating_sub(before);
    println!("CPU while hidden: {used:.1?} in {:.1?}", started.elapsed());
    if let Some((private, working)) = memory() {
        println!("Memory: {private:.1} MB private, {working:.1} MB working set");
    }
    std::process::exit(0);
}

fn report(what: &str, times: &mut [Duration]) {
    times.sort_unstable();
    let Some(&worst) = times.last() else { return println!("{what}: no samples") };
    let at = |share: usize| times[times.len() * share / 100];
    println!("{what}: median {:.2?}, p95 {:.2?}, worst {worst:.2?}, {} samples", at(50), at(95), times.len());
}

fn press() {
    let input = |key: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_F24];
    let down = keys.iter().map(|&key| input(key, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|&key| input(key, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = down.chain(up).collect();
    // SAFETY: the slice and the element size describe the same array.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

fn cpu_time() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four valid out pointers and the pseudo handle of this process.
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) };
    let ticks = |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100)
}

fn memory() -> Option<(f64, f64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let target = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
    // SAFETY: the extended struct starts with the basic one, and `size` tells which one it is.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), target, size) }.ok()?;
    let megabytes = |bytes: usize| bytes as f64 / 1_048_576.0;
    Some((megabytes(counters.PrivateUsage), megabytes(counters.WorkingSetSize)))
}
