//! The welcome and the settings, in a window of their own. It exists only while it is open.

mod demo;
mod layout;
mod paint;
mod pin;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use flitbar_core::convert::encode_url;
use flitbar_core::features::Feature;
use flitbar_core::language::{self, fill, tr};
use flitbar_core::motion::Motion;
use flitbar_core::settings::{Hotkey, Settings};
use flitbar_core::updates::PROJECT;
use flitbar_index::Speed;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MOD_NOREPEAT, RegisterHotKey, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey,
    VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

pub use layout::Page;
use layout::{Action, DriveLine, Facts, HEIGHT, Item, WIDTH};
use paint::{FOOT, Painter, Scene};

use crate::catalog::{self, Loaded, Pixels};
use crate::files::{Files, State, drives, wanted};
use crate::store::Store;
use crate::theme::Theme;
use crate::window::{CHECK_SETTINGS, HOTKEY_PAUSE, SHOW, UPDATE, animations, modifiers};
use crate::{autostart, context_menu, open, update, windows_search};

const CLASS: PCWSTR = w!("FlitbarPanel");
const LOADED: u32 = WM_APP;
const TIMER: usize = 1;
const TRY_HOTKEY: i32 = 1;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

struct Panel {
    window: HWND,
    /// The search window, which owns the hotkey and reads the settings again when told to.
    main: HWND,
    store: Store,
    files: Files,
    facts: Facts,
    items: Vec<Item>,
    theme: Theme,
    painter: Option<Painter>,
    scale: f32,
    logo: Option<Pixels>,
    hovered: Option<Action>,
    pressed: Option<Action>,
    focused: Option<Action>,
    scroll: Motion,
    page: Motion,
    from: f32,
    tab: Motion,
    switches: HashMap<String, Motion>,
    busy: f32,
    /// The bar of the download, from 0 to 1.
    progress: Motion,
    /// Seconds since the scene of the showcase began.
    time: f32,
    /// Goes on to the next feature until someone picks one.
    tour: bool,
    moving: bool,
    last: Option<Instant>,
    loaded: (Sender<Loaded>, Receiver<Loaded>),
    folders: (Sender<String>, Receiver<String>),
    /// Sent by Explorer when the taskbar is new.
    taskbar_created: u32,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Lets go of the window and its graphics when Flitbar ends.
pub fn discard() {
    drop(PANEL.take());
}

/// Draws the next step of everything that moves. `false` when all is at rest.
pub fn move_on() -> bool {
    PANEL.with(|panel| panel.try_borrow_mut().is_ok_and(|mut panel| panel.as_mut().is_some_and(Panel::move_on)))
}

/// Opens the window at a page, or brings it to the front.
pub fn open(main: HWND, store: Store, files: Files, page: Page, problem: Option<String>) -> Result<()> {
    let existing = PANEL.with(|panel| {
        let mut panel = panel.try_borrow_mut().ok()?;
        let panel = panel.as_mut()?;
        panel.facts.settings = panel.store.load_settings().unwrap_or_default();
        panel.go(page);
        Some(panel.window)
    });
    let window = match existing {
        Some(window) => window,
        None => create(main, store, files, page, problem)?,
    };
    // SAFETY: our own window.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

fn create(main: HWND, store: Store, files: Files, page: Page, problem: Option<String>) -> Result<HWND> {
    let (mut mouse, mut dpi, mut dpi_y) = (POINT::default(), 96, 96);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: all out pointers are valid, the class name and procedure live for the whole program.
    // Registering the class a second time fails without harm.
    let window = unsafe {
        let _ = GetCursorPos(&mut mouse);
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let instance = GetModuleHandleW(None)?;
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // The number `build.rs` gives the icon.
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let (width, height) = outer_size(dpi);
        let RECT { left, top, right, bottom } = info.rcWork;
        let (x, y) = ((left + right - width) / 2, (top + bottom - height) / 2);
        let (extended, title) = (WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, w!("Flitbar"));
        CreateWindowExW(extended, CLASS, title, STYLE, x, y, width, height, None, None, Some(instance.into()), None)?
    };
    let settings = store.load_settings().unwrap_or_default();
    let mut panel = Panel {
        window,
        main,
        store,
        files,
        theme: Theme::solid(settings.look),
        facts: Facts {
            page,
            autostart: autostart::is_on(),
            context_menu: context_menu::is_on(),
            search_hidden: windows_search::hides_button(),
            search_keys: windows_search::has_keys(),
            restart: windows_search::needs_restart(main, settings.hotkey),
            settings,
            capturing: false,
            problem,
            drives: Vec::new(),
            version: update::version(),
            update: update::status(),
            shown: Feature::Tools,
        },
        items: Vec::new(),
        painter: None,
        scale: dpi as f32 / 96.0,
        logo: None,
        hovered: None,
        pressed: None,
        focused: None,
        scroll: Motion::default(),
        page: Motion::at(1.0),
        from: 1.0,
        tab: Motion::default(),
        switches: HashMap::new(),
        busy: 0.0,
        progress: Motion::default(),
        time: 0.0,
        tour: true,
        moving: animations(),
        last: None,
        loaded: channel(),
        folders: channel(),
        // SAFETY: a constant string.
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    panel.style();
    panel.find_drives();
    panel.arrange();
    if let Ok(program) = std::env::current_exe() {
        let wanted = vec![("logo".to_owned(), program.to_string_lossy().into_owned())];
        catalog::load_icons(window.0 as isize, LOADED, 256, wanted, panel.loaded.0.clone());
    }
    pin::describe(window);
    // SAFETY: our own window. The timer ends with it.
    unsafe { SetTimer(Some(window), TIMER, 100, None) };
    PANEL.set(Some(panel));
    Ok(window)
}

fn outer_size(dpi: u32) -> (i32, i32) {
    let scale = dpi as f32 / 96.0;
    let mut size = RECT { right: (WIDTH * scale) as i32, bottom: (HEIGHT * scale) as i32, ..Default::default() };
    // SAFETY: the out pointer is valid.
    let _ = unsafe { AdjustWindowRectExForDpi(&mut size, STYLE, false, WS_EX_APPWINDOW, dpi) };
    (size.right - size.left, size.bottom - size.top)
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_DESTROY {
        // Only now nothing uses it any more. A borrow would mean it is closing from within itself.
        let closed = PANEL.with(|panel| panel.try_borrow_mut().ok().and_then(|mut panel| panel.take()));
        if let Some(panel) = closed {
            pin::forget(window);
            panel.closed();
        }
        return LRESULT(0);
    }
    let handled = PANEL.with(|panel| {
        let mut panel = panel.try_borrow_mut().ok()?;
        panel.as_mut().and_then(|panel| panel.handle(message, wparam, lparam))
    });
    // SAFETY: forwards exactly what Windows passed in.
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
}

fn held(keys: &[VIRTUAL_KEY]) -> bool {
    // SAFETY: no pointers involved.
    keys.iter().any(|key| unsafe { GetKeyState(key.0.into()) } < 0)
}

impl Panel {
    fn handle(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = |lparam: LPARAM| {
            let (x, y) = (lparam.0 as i16, (lparam.0 >> 16) as i16);
            (f32::from(x) / self.scale, f32::from(y) / self.scale)
        };
        match message {
            WM_KEYDOWN | WM_SYSKEYDOWN if self.facts.capturing => self.capture(VIRTUAL_KEY(wparam.0 as u16)),
            WM_SYSCHAR if self.facts.capturing => {}
            WM_KEYDOWN => self.key(VIRTUAL_KEY(wparam.0 as u16)),
            WM_MOUSEMOVE => {
                let (x, y) = point(lparam);
                self.hover(x, y);
            }
            WM_MOUSELEAVE => {
                self.hovered = None;
                self.draw();
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point(lparam);
                self.focused = None;
                self.pressed = self.action_at(x, y);
                self.draw();
            }
            WM_LBUTTONUP => {
                let (x, y) = point(lparam);
                let released = self.action_at(x, y);
                if let Some(action) = self.pressed.take().filter(|pressed| Some(pressed) == released.as_ref()) {
                    self.act(action);
                }
            }
            WM_MOUSEWHEEL => {
                let steps = f32::from((wparam.0 >> 16) as i16) / 120.0;
                self.scroll_to(self.scroll.target() - steps * 64.0);
                self.draw();
            }
            WM_TIMER => self.look_around(),
            LOADED => {
                while let Ok(loaded) = self.loaded.1.try_recv() {
                    match loaded {
                        Loaded::Icon(_, pixels) => self.logo = Some(pixels),
                        Loaded::Failed(message) => {
                            self.facts.problem = Some(message);
                            self.arrange();
                        }
                        _ => {}
                    }
                }
                while let Ok(folder) = self.folders.1.try_recv() {
                    let mut settings = self.facts.settings.clone();
                    if !settings.files.exclude.contains(&folder) {
                        settings.files.exclude.push(folder);
                    }
                    self.save(settings, Speed::Fast);
                }
                self.draw();
            }
            WM_DEVICECHANGE => {
                self.find_drives();
                self.arrange();
                self.draw();
                return None;
            }
            // Losing the focus while waiting for keys would leave Flitbar without a hotkey.
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize && self.facts.capturing => {
                self.stop_capture();
                return None;
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                self.style();
                self.draw();
                return None;
            }
            WM_DPICHANGED => {
                self.scale = (wparam.0 & 0xFFFF) as f32 / 96.0;
                self.painter = None;
                // SAFETY: Windows passes a pointer to a rectangle with this message.
                let RECT { left, top, right, bottom } = unsafe { *(lparam.0 as *const RECT) };
                let flags = SWP_NOACTIVATE | SWP_NOZORDER;
                // SAFETY: our own window.
                let _ = unsafe { SetWindowPos(self.window, None, left, top, right - left, bottom - top, flags) };
                self.draw();
            }
            WM_DISPLAYCHANGE => {
                self.painter = None;
                self.draw();
                return None;
            }
            // Windows has to answer this itself. `ValidateRect` leaves some requests open, which then come forever.
            WM_PAINT => {
                self.draw();
                return None;
            }
            _ if message == self.taskbar_created => {
                // Not asked again: trying the keys now could take them from an Explorer that is just starting.
                self.facts.restart = false;
                self.arrange();
                self.draw();
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn style(&mut self) {
        self.theme = Theme::solid(self.facts.settings.look);
        let set = |attribute: DWMWINDOWATTRIBUTE, value: u32| {
            // SAFETY: both attributes are 4 byte values.
            let _ = unsafe { DwmSetWindowAttribute(self.window, attribute, (&raw const value).cast(), 4) };
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, self.theme.dark.into());
        // The title bar in the colour of the window, as 0x00BBGGRR.
        let channel = |value: f32| (value * 255.0).round() as u32;
        let tint = self.theme.tint;
        set(DWMWA_CAPTION_COLOR, channel(tint.r) | channel(tint.g) << 8 | channel(tint.b) << 16);
    }

    fn find_drives(&mut self) {
        let files = &self.facts.settings.files;
        let mut line = |drive: drives::Drive| {
            // Shown as they would be if files were searched, so the choice is visible before it is made.
            let on = wanted(files, &drive);
            DriveLine {
                id: drive.id,
                root: drive.root,
                label: drive.label,
                removable: drive.removable,
                on,
                state: None,
            }
        };
        self.facts.drives = drives::all().into_iter().map(&mut line).collect();
        self.read_states();
    }

    fn read_states(&mut self) -> bool {
        let states: Vec<(String, State)> = self.files.states();
        let mut changed = false;
        for drive in &mut self.facts.drives {
            let state = states.iter().find(|(id, _)| *id == drive.id).map(|(_, state)| *state);
            changed |= drive.state != state;
            drive.state = state;
        }
        changed
    }

    /// Runs a few times per second, but only while the window is open.
    fn look_around(&mut self) {
        let update = update::status();
        let news = update != self.facts.update;
        self.facts.update = update;
        let changed = self.read_states() | news;
        if changed {
            self.arrange();
        }
        if changed {
            self.draw();
        }
    }

    fn move_on(&mut self) -> bool {
        // SAFETY: our own window.
        let shown = unsafe { IsWindowVisible(self.window).as_bool() && !IsIconic(self.window).as_bool() };
        let busy = self.moving
            && shown
            && self.items.iter().any(|item| {
                matches!(item.part, layout::Part::Status { busy: true, .. } | layout::Part::Hero { busy: true })
            });
        let stage = self.moving && shown && self.items.iter().any(|item| matches!(item.part, layout::Part::Stage(_)));
        let rests = !self.page.is_moving() && !self.scroll.is_moving() && !self.tab.is_moving();
        if rests && !busy && !stage && !self.switches.values().any(Motion::is_moving) {
            self.last = None;
            return false;
        }
        let now = Instant::now();
        let seconds = self.last.replace(now).map_or(0.008, |last| (now - last).as_secs_f32().min(0.035));
        self.page.step(seconds, 0.07, 0.01);
        self.scroll.step(seconds, 0.05, 0.4);
        self.tab.step(seconds, 0.045, 0.4);
        self.progress.step(seconds, 0.16, 0.001);
        for switch in self.switches.values_mut() {
            switch.step(seconds, 0.045, 0.01);
        }
        self.busy = if busy { self.busy + seconds } else { 0.0 };
        let mut still = rests && !busy && !self.switches.values().any(Motion::is_moving);
        if stage {
            let demo = demo::demo(self.facts.shown);
            still &= !demo.moves(self.time);
            self.time += seconds;
            if self.time > demo.length() {
                if self.tour {
                    self.facts.shown = demo::next(self.facts.shown);
                    self.arrange();
                }
                self.time = 0.0;
                still = false;
            }
        }
        if !still {
            self.draw();
        }
        true
    }

    fn arrange(&mut self) {
        self.items = layout::items(&self.facts);
        self.scroll_to(self.scroll.target());
        for item in &self.items {
            if let (Some(name), layout::Part::Switch { on, .. } | layout::Part::Toggle { on, .. }) =
                (item.name(), &item.part)
            {
                let on = f32::from(u8::from(*on));
                let motion = self.switches.entry(name.to_owned()).or_insert(Motion::at(on));
                if self.moving { motion.go(on) } else { motion.jump(on) }
            }
            if let layout::Part::Progress { percent } = item.part {
                let part = percent as f32 / 100.0;
                if self.moving { self.progress.go(part) } else { self.progress.jump(part) }
            }
            if matches!(item.part, layout::Part::Tab { selected: true, .. }) {
                let top = item.area.top;
                // It slides between tabs, but does not fly in from the top of the window.
                if self.moving && self.tab.value > 0.0 { self.tab.go(top) } else { self.tab.jump(top) }
            }
        }
    }

    fn visible_bottom(&self) -> f32 {
        if self.facts.page.is_alone() { HEIGHT - FOOT } else { HEIGHT }
    }

    /// Above this nothing scrolls.
    fn scroll_top(&self) -> f32 {
        let stage = self.items.iter().find(|item| matches!(item.part, layout::Part::Stage(_)));
        stage.map_or(0.0, |item| item.area.top + item.area.height + 4.0)
    }

    fn scroll_to(&mut self, scroll: f32) {
        let ends = self.items.iter().filter(|item| item.scrolls).map(|item| item.area.top + item.area.height);
        let end = ends.fold(0.0, f32::max) + 16.0;
        let scroll = scroll.clamp(0.0, (end - self.visible_bottom()).max(0.0));
        if self.moving { self.scroll.go(scroll) } else { self.scroll.jump(scroll) }
    }

    fn action_at(&self, x: f32, y: f32) -> Option<Action> {
        let hit = |item: &&Item| {
            let inside = !item.scrolls || (self.scroll_top()..self.visible_bottom()).contains(&y);
            inside && item.area.contains(x, if item.scrolls { y + self.scroll.value } else { y })
        };
        self.items.iter().filter(|item| item.action.is_some()).find(hit).and_then(|item| item.action.clone())
    }

    fn hover(&mut self, x: f32, y: f32) {
        let hovered = self.action_at(x, y);
        if hovered != self.hovered {
            self.hovered = hovered;
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is valid for the call.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            self.draw();
        }
    }

    fn draw(&mut self) {
        // A lost graphics device shows up as an error; a new painter fixes it.
        for _ in 0..2 {
            if self.painter.is_none() {
                self.painter = Painter::new(self.window, self.scale).ok();
            }
            let top = self.scroll_top();
            let Some(painter) = &mut self.painter else { return };
            let scene = Scene {
                items: &self.items,
                theme: &self.theme,
                logo: self.logo.as_ref(),
                hovered: self.hovered.as_ref(),
                focused: self.focused.as_ref(),
                scroll: self.scroll.value,
                welcome: self.facts.page.is_alone(),
                progress: self.progress.value,
                page: self.page.value,
                from: self.from,
                tab: self.tab.value,
                switches: &self.switches,
                busy: self.busy,
                top,
                // Without animations the scene is shown at its end.
                time: if self.moving { self.time } else { f32::MAX },
            };
            if painter.draw(&scene).is_ok() {
                return;
            }
            self.painter = None;
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        match key {
            VK_TAB => self.focus_next(held(&[VK_SHIFT])),
            VK_ESCAPE => self.close(),
            VK_SPACE | VK_RETURN => {
                let main = |item: &&Item| matches!(item.part, layout::Part::Button { main: true, .. });
                let main = || self.items.iter().find(main).and_then(|item| item.action.clone());
                if let Some(action) = self.focused.clone().or_else(main) {
                    self.act(action);
                }
            }
            _ => {}
        }
    }

    fn focus_next(&mut self, back: bool) {
        let usable: Vec<&Item> = self.items.iter().filter(|item| item.action.is_some()).collect();
        if usable.is_empty() {
            return;
        }
        let count = usable.len();
        let current = usable.iter().position(|item| item.action == self.focused);
        let next = match current {
            None if back => count - 1,
            None => 0,
            Some(at) => (at + if back { count - 1 } else { 1 }) % count,
        };
        let item = usable[next];
        let (action, area, scrolls) = (item.action.clone(), item.area, item.scrolls);
        self.focused = action;
        if scrolls {
            let bottom = area.top + area.height + 16.0 - self.visible_bottom();
            self.scroll_to(self.scroll.target().clamp(bottom.min(area.top - 16.0), area.top - 16.0));
        }
        self.draw();
    }

    fn go(&mut self, page: Page) {
        // The next step of the welcome comes from the right, the one before from the left.
        self.from = if page.step() < self.facts.page.step() { -1.0 } else { 1.0 };
        self.moving = animations();
        if self.moving && page != self.facts.page {
            self.page.jump(0.0);
            self.page.go(1.0);
        }
        self.switches.clear();
        self.time = 0.0;
        self.facts.page = page;
        self.facts.problem = None;
        self.scroll.jump(0.0);
        self.focused = None;
        self.hovered = None;
        self.arrange();
        self.draw();
    }

    /// Writes the settings and tells the search window to read them.
    fn save(&mut self, settings: Settings, speed: Speed) {
        if let Err(error) = self.store.save_settings(&settings) {
            self.facts.problem = Some(fill("Settings: {}", &[&error]));
        } else {
            if settings.files != self.facts.settings.files {
                // First, so the speed chosen here counts. The search window sends the same settings again.
                self.files.configure(&settings.files, speed);
            }
            self.facts.settings = settings;
            // SAFETY: posting to a window of our own.
            let _ = unsafe { PostMessageW(Some(self.main), CHECK_SETTINGS, WPARAM(0), LPARAM(0)) };
        }
        self.find_drives();
        self.style();
        self.arrange();
        self.draw();
    }

    fn act(&mut self, action: Action) {
        let mut settings = self.facts.settings.clone();
        let mut speed = Speed::Fast;
        match action {
            Action::Go(page) => return self.go(page),
            Action::Finish => {
                self.close();
                // SAFETY: posting to a window of our own.
                let _ = unsafe { PostMessageW(Some(self.main), SHOW, WPARAM(0), LPARAM(0)) };
                return;
            }
            Action::Hotkey if self.facts.capturing => return self.stop_capture(),
            Action::Hotkey => {
                self.facts.capturing = true;
                self.facts.problem = None;
                self.pause_hotkey(true);
                self.arrange();
                return self.draw();
            }
            Action::Show(feature) => {
                self.tour = false;
                self.facts.shown = feature;
                self.time = 0.0;
                self.arrange();
                return self.draw();
            }
            Action::Feature(feature, on) => {
                settings.features.set(feature, on);
                self.tour = false;
                self.facts.shown = feature;
                self.time = 0.0;
            }
            Action::ShowFilter(filter, on) => settings.show_filter(filter, on),
            Action::Tray(on) => settings.tray = on,
            Action::Language(language) => {
                settings.language = Some(language);
                language::choose(language);
            }
            Action::Look(look) => settings.look = look,
            Action::Start(start) => settings.start = start,
            Action::Autostart(on) => {
                self.facts.problem = autostart::set(on).err();
                self.facts.autostart = autostart::is_on();
                self.arrange();
                return self.draw();
            }
            Action::ContextMenu(on) => {
                self.facts.problem = context_menu::set(self.main, on).err();
                self.facts.context_menu = context_menu::is_on();
                self.arrange();
                return self.draw();
            }
            Action::HideSearch(on) => {
                self.facts.problem = windows_search::hide_button(on).err();
                self.facts.search_hidden = windows_search::hides_button();
                self.arrange();
                return self.draw();
            }
            Action::SearchKeys(on) => {
                self.facts.problem = windows_search::take_keys(on).err();
                self.facts.search_keys = windows_search::has_keys();
                self.facts.restart = windows_search::needs_restart(self.main, settings.hotkey);
                self.arrange();
                return self.draw();
            }
            Action::RestartTaskbar => {
                let (windows, created) = ([self.window.0 as isize, self.main.0 as isize], self.taskbar_created);
                return self.start(move || {
                    windows_search::restart_explorer()?;
                    // Explorer tells everyone itself, but that does not always arrive. Twice does no harm.
                    for window in windows {
                        // SAFETY: posting to a window that is gone fails without side effects.
                        let _ = unsafe { PostMessageW(Some(HWND(window as _)), created, WPARAM(0), LPARAM(0)) };
                    }
                    Ok(())
                });
            }
            Action::Index { quietly } => {
                settings.files.enabled = true;
                speed = if quietly { Speed::Gentle } else { Speed::Fast };
            }
            Action::NoFiles => settings.files.enabled = false,
            Action::Rebuild => return self.files.rebuild(),
            Action::Drive(id, on) => {
                settings.files.drives.insert(id, on);
            }
            Action::Include(entry) => settings.files.exclude.retain(|excluded| *excluded != entry),
            Action::DefaultExclusions => settings.files.exclude = flitbar_core::settings::Files::default().exclude,
            Action::AddFolder => return self.pick_folder(),
            Action::OpenFile => {
                let path = self.store.settings.to_string_lossy().into_owned();
                return self.start(move || {
                    std::process::Command::new("notepad.exe").arg(path).spawn().map(drop).map_err(|e| e.to_string())
                });
            }
            Action::ReportBug => {
                let address = format!(
                    "{PROJECT}/issues/new?template=bug.yml&version={}&windows={}",
                    self.facts.version,
                    encode_url(&open::windows_version())
                );
                return self.start(move || open::shell(&address, false));
            }
            Action::WhatsNew => return self.start(|| open::shell(&format!("{PROJECT}/releases"), false)),
            Action::LookForUpdate => {
                let channel = settings.updates.channel.unwrap_or(self.facts.version.channel());
                std::thread::spawn(move || update::check(channel));
                return;
            }
            Action::Update => {
                return self.go(Page::Update);
            }
            Action::Install => {
                // It goes on if this window closes.
                std::thread::spawn(update::install);
                return;
            }
            Action::Later => {
                self.close();
                // SAFETY: posting to a window of our own.
                let _ = unsafe { PostMessageW(Some(self.main), UPDATE, WPARAM(0), LPARAM(0)) };
                return;
            }
            Action::Channel(channel) => {
                settings.updates.channel = Some(channel);
                // What was found may not fit the other channel.
                std::thread::spawn(move || update::check(channel));
            }
            Action::Daily(on) => settings.updates.daily = on,
            Action::OpenProject => return self.start(|| open::shell(PROJECT, false)),
        }
        self.save(settings, speed);
    }

    /// Runs something that may take a while and shows a failure in the window.
    fn start(&self, job: impl FnOnce() -> std::result::Result<(), String> + Send + 'static) {
        let (sender, window) = (self.loaded.0.clone(), self.window.0 as isize);
        std::thread::spawn(move || {
            if let Err(message) = job()
                && sender.send(Loaded::Failed(message)).is_ok()
            {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), LOADED, WPARAM(0), LPARAM(0)) };
            }
        });
    }

    /// The dialog runs on a thread of its own, because it has its own message loop.
    fn pick_folder(&self) {
        let (sender, window) = (self.folders.0.clone(), self.window.0 as isize);
        std::thread::spawn(move || {
            let owner = HWND(window as _);
            // SAFETY: COM is balanced on this thread, every COM object is dropped inside `ask_folder`, and
            // posting to a window that is gone fails without side effects.
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                    return;
                }
                if let Ok(folder) = ask_folder(owner)
                    && sender.send(folder).is_ok()
                {
                    let _ = PostMessageW(Some(owner), LOADED, WPARAM(0), LPARAM(0));
                }
                CoUninitialize();
            }
        });
    }

    fn pause_hotkey(&self, pause: bool) {
        // Sent, not posted: the keys must be free before they are tried and taken back afterwards.
        // SAFETY: a window of our own on this thread.
        unsafe { SendMessageW(self.main, HOTKEY_PAUSE, Some(WPARAM(pause.into())), None) };
    }

    fn stop_capture(&mut self) {
        self.facts.capturing = false;
        self.pause_hotkey(false);
        self.arrange();
        self.draw();
    }

    fn capture(&mut self, key: VIRTUAL_KEY) {
        const MODIFIERS: [VIRTUAL_KEY; 11] = [
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LWIN,
            VK_RWIN,
        ];
        if MODIFIERS.contains(&key) {
            return;
        }
        if key == VK_ESCAPE {
            return self.stop_capture();
        }
        let hotkey = Hotkey {
            ctrl: held(&[VK_CONTROL]),
            alt: held(&[VK_MENU]),
            shift: held(&[VK_SHIFT]),
            win: held(&[VK_LWIN, VK_RWIN]),
            key: key.0,
        };
        // The same rules as for the settings file. Keys without a name come back different or not at all.
        if hotkey.to_string().parse() != Ok(hotkey) {
            self.facts.problem =
                Some(tr("Use Ctrl, Alt or Win together with a letter, a digit, Space or an F key").into());
            self.arrange();
            return self.draw();
        }
        // SAFETY: our own window and id. The hotkey is only tried and given back at once.
        let free = unsafe {
            let free = RegisterHotKey(Some(self.window), TRY_HOTKEY, modifiers(hotkey) | MOD_NOREPEAT, key.0.into());
            let _ = UnregisterHotKey(Some(self.window), TRY_HOTKEY);
            free.is_ok()
        };
        if !free {
            self.facts.problem = Some(fill("Another app uses {}", &[&hotkey]));
            self.arrange();
            return self.draw();
        }
        self.facts.problem = None;
        self.facts.capturing = false;
        self.save(Settings { hotkey, ..self.facts.settings.clone() }, Speed::Fast);
        self.pause_hotkey(false);
    }

    fn close(&self) {
        // Posted, because destroying the window needs `PANEL`, which is in use here.
        // SAFETY: our own window.
        let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    fn closed(self) {
        if self.facts.capturing {
            self.pause_hotkey(false);
        }
        // Closing the welcome early counts as well. Nobody wants to see it twice.
        if !self.facts.settings.welcomed
            && let Ok(settings) = self.store.load_settings()
            && self.store.save_settings(&Settings { welcomed: true, ..settings }).is_ok()
        {
            // SAFETY: posting to a window of our own.
            let _ = unsafe { PostMessageW(Some(self.main), CHECK_SETTINGS, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// # Safety
/// COM has to be initialised on this thread.
unsafe fn ask_folder(owner: HWND) -> Result<String> {
    // SAFETY: the caller initialised COM, and the name is freed after copying.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.Show(Some(owner))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let folder = name.to_string();
        CoTaskMemFree(Some(name.0.cast()));
        Ok(folder?)
    }
}
