use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flitbar_core::features::Feature;
use flitbar_core::field::{Move, TextField};
use flitbar_core::filter::{self, Filter};
use flitbar_core::language::{self, Language, fill, tr};
use flitbar_core::motion::Motion;
use flitbar_core::settings::{Hotkey, Settings};
use flitbar_core::tools::{Tool, describe};
use flitbar_core::updates::{Status, Version};
use flitbar_index::{FileQuery, Speed};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Dwm::{
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmFlush,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::LANG_GERMAN;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VIRTUAL_KEY, VK_A, VK_APPS, VK_BACK, VK_C, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_HOME, VK_LEFT, VK_OEM_COMMA, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP, VK_V, VK_X,
};
use windows::Win32::UI::Shell::{NIN_SELECT, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::catalog::{self, Loaded, Pixels};
use crate::clipboard::Content;
use crate::files::Files;
use crate::panel::{self, Page};
use crate::preview::{self, Preview, Source};
use crate::render::{GEAR, MARGIN, Renderer, View};
use crate::search::{Action, Command, Forget, Row, Search, blocker_rows};
use crate::store::Store;
use crate::theme::{Metrics, Theme};
use crate::tray::{self, Choice};
use crate::{
    autostart, blockers, card, clipboard, context_menu, open, ports, project, selection, switcher, tools, update,
    windows_search,
};

pub const CLASS: PCWSTR = w!("FlitbarWindow");
/// Posted by a second start of Flitbar.
pub const SHOW: u32 = WM_APP;
pub const HIDE: u32 = WM_APP + 1;
/// Posted by `flitbar --quit`, which the installer uses.
pub const QUIT: u32 = WM_APP + 4;
const LOADED: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 6;
/// Posted by the card and the settings to install the update that was found.
pub const UPDATE: u32 = WM_APP + 7;
/// Posted when the right click menu gave files.
pub const GIVEN: u32 = WM_APP + 8;
/// Comes with `SHOW` when someone started Flitbar again, usually by a click in the taskbar.
pub const BY_CLICK: usize = 1;
/// Posted when the settings on disk changed.
pub const CHECK_SETTINGS: u32 = WM_APP + 3;
/// Sent to free the hotkey while a new one is chosen, and to take it back.
pub const HOTKEY_PAUSE: u32 = WM_APP + 5;

/// Enter on the icon next to the clock. Missing in the `windows` crate.
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const HOTKEY: i32 = 1;
const CARET: usize = 1;
const RESCAN_AFTER: Duration = Duration::from_secs(600);

/// What the benchmark wants to know.
pub enum Event {
    Shown(Instant),
    Typed(Duration),
}

struct App {
    window: HWND,
    store: Option<Store>,
    settings: Settings,
    settings_seen: Option<SystemTime>,
    metrics: Metrics,
    theme: Theme,
    renderer: Option<Renderer>,
    scale: f32,
    origin: POINT,
    search: Search,
    icons: HashMap<String, Pixels>,
    /// Icons of files that were asked for, so none is loaded twice.
    icons_asked: HashSet<String>,
    files: Option<Files>,
    /// The number of the newest file search.
    file_search: usize,
    /// Counts how often the selection in Explorer was asked for, so late answers can be told apart.
    selection_asked: u64,
    home: String,
    field: TextField,
    rows: Vec<Row>,
    /// The rows are an answer or a message, and stay until something is typed.
    fixed: bool,
    /// The window Flitbar was opened from.
    before: HWND,
    /// Repositories that were asked for their state since Flitbar opened.
    projects_asked: HashSet<String>,
    /// The kind below the mouse.
    filter_hover: Option<Filter>,
    /// The update someone does not want today.
    postponed: Option<Version>,
    selected: usize,
    /// The selection was moved with the arrow keys, so the space bar no longer types.
    stepped: bool,
    /// Shown instead of the other rows.
    preview: Option<Preview>,
    /// The process that ends with the next Enter.
    armed: Option<Action>,
    visible: bool,
    hidden: Instant,
    motion: Moving,
    gear: bool,
    /// Sent by Explorer when the taskbar is new, after a crash for example.
    taskbar_created: u32,
    caret: bool,
    surrogate: Option<u16>,
    mouse: POINT,
    loaded: (Sender<Loaded>, Receiver<Loaded>),
    scanned: Instant,
    bench: Option<Sender<Event>>,
}

/// What moves on the screen. While nothing does, nothing is drawn.
#[derive(Default)]
struct Moving {
    wanted: bool,
    /// From 0 when the window opens to 1.
    open: Motion,
    height: Motion,
    highlight: Motion,
    /// From 0 when the rows appear to 1.
    rows: Motion,
    last: Option<Instant>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// A hotkey of its own, where to report, and what presses the keys once the window exists.
pub type Bench = (Hotkey, Sender<Event>, Box<dyn FnOnce(isize) + Send>);

/// Creates the hidden window and runs until Flitbar quits.
pub fn run(bench: Option<Bench>) -> Result<()> {
    let window = create_window()?;
    // The benchmark must neither read nor change what the user has.
    let store = if bench.is_some() { None } else { Store::new() };
    speak(None);
    let (mut settings, mut notice) = match store.as_ref().map(Store::load_settings) {
        Some(Err(error)) => (Settings::default(), Some(fill("Settings: {}", &[&error]))),
        Some(Ok(settings)) => (settings, None),
        None => (Settings::default(), None),
    };
    speak(settings.language);
    // A file with a mistake must not be replaced by the defaults.
    let broken = notice.is_some();
    let (bench, driver) = match bench {
        Some((hotkey, events, driver)) => {
            settings.hotkey = hotkey;
            (Some(events), Some(driver))
        }
        None => (None, None),
    };
    let history = store.as_ref().map(Store::load_history).unwrap_or_default();
    let mut app = App {
        window,
        settings_seen: store.as_ref().and_then(Store::settings_changed),
        store,
        metrics: Metrics::new(settings.look, settings.has_filters()),
        theme: Theme::current(settings.look),
        settings,
        renderer: None,
        scale: 0.0,
        origin: POINT::default(),
        search: Search::new(history),
        icons: HashMap::new(),
        icons_asked: HashSet::new(),
        files: None,
        file_search: 0,
        selection_asked: 0,
        home: std::env::var("USERPROFILE").unwrap_or_default(),
        field: TextField::default(),
        rows: Vec::new(),
        fixed: false,
        before: HWND::default(),
        projects_asked: HashSet::new(),
        filter_hover: None,
        postponed: None,
        selected: 0,
        stepped: false,
        preview: None,
        armed: None,
        visible: false,
        hidden: Instant::now(),
        motion: Moving::default(),
        gear: false,
        // SAFETY: a constant string.
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        caret: true,
        surrogate: None,
        mouse: POINT::default(),
        loaded: channel(),
        scanned: Instant::now(),
        bench,
    };
    app.search.repository_hint = open::repository_hint(app.settings.editor.as_deref());
    app.use_features();
    app.start_files();
    app.style_window();
    app.place();
    app.prepare();
    app.scan();
    app.show_tray();
    if app.store.is_some() {
        // Without it everything else still works.
        let _ = context_menu::start(window);
        std::thread::spawn(update::clean_up);
    }
    if let Err(message) = app.register_hotkey() {
        notice = Some(message);
    }
    if app.store.is_some() && !app.settings.welcomed && !broken {
        // Someone who has never used a launcher needs to know how to open it.
        app.open_panel(Page::Hello, notice.take());
    }
    if let Some(text) = notice {
        app.show();
        app.note(&text);
    }
    APP.set(Some(app));
    if let Some(driver) = driver {
        let window = window.0 as isize;
        std::thread::spawn(move || driver(window));
    }
    message_loop();
    // Before the thread ends. The destructors of thread locals run when Windows already takes the process
    // apart, and Direct3D crashes there.
    context_menu::stop();
    panel::discard();
    card::discard();
    drop(APP.take());
    Ok(())
}

fn message_loop() {
    let mut message = MSG::default();
    // SAFETY: a standard message loop, `message` is valid for every call.
    unsafe {
        loop {
            if move_on() {
                // Keys and clicks come before the next picture.
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                let _ = DwmFlush();
            } else {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    return;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

/// Draws the next step of everything that moves. `false` when all is at rest.
fn move_on() -> bool {
    let search = APP.with(|app| app.try_borrow_mut().is_ok_and(|mut app| app.as_mut().is_some_and(App::move_on)));
    panel::move_on() | card::move_on() | search
}

/// Whether Windows shows animations. People switch them off because movement makes them sick.
pub fn animations() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: the setting is a BOOL and the pointer valid for the call.
    let known =
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()) };
    known.is_err() || on.as_bool()
}

fn create_window() -> Result<HWND> {
    // SAFETY: the class name and procedure live for the whole program.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            w!("Flitbar"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == TRAY && lparam.0 as u32 & 0xFFFF == WM_CONTEXTMENU {
        // The menu has a message loop of its own, so `App` must not be in use meanwhile.
        let hotkey = APP.with(|app| Some(app.try_borrow().ok()?.as_ref()?.settings.hotkey.to_string()));
        if let Some(choice) = tray::menu(window, &hotkey.unwrap_or_default()) {
            APP.with(|app| {
                if let Ok(mut app) = app.try_borrow_mut()
                    && let Some(app) = app.as_mut()
                {
                    app.choose(choice);
                }
            });
        }
        return LRESULT(0);
    }
    // Showing or moving the window sends messages while `App` is in use. Those take the default way,
    // only losing the focus has to be remembered.
    let handled = APP.with(|app| match app.try_borrow_mut() {
        Ok(mut app) => app.as_mut().and_then(|app| app.handle(message, wparam, lparam)),
        Err(_) => {
            if message == WM_ACTIVATE && wparam.0 & 0xFFFF == WA_INACTIVE as usize {
                // SAFETY: posting to our own window.
                let _ = unsafe { PostMessageW(Some(window), HIDE, WPARAM(0), LPARAM(0)) };
            }
            None
        }
    });
    // SAFETY: forwards exactly what Windows passed in.
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
}

impl App {
    fn handle(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match message {
            WM_HOTKEY if wparam.0 == windows_search::SNIP as usize => {
                self.start(|| open::shell("ms-screenclip:", false));
            }
            WM_HOTKEY if self.visible => self.hide(),
            WM_HOTKEY if !game_running() => self.show(),
            // The click took the focus and closed the window already. Like any taskbar button it only closes then.
            SHOW if wparam.0 == BY_CLICK && self.hidden.elapsed() < Duration::from_millis(400) => {}
            SHOW => self.show(),
            GIVEN => self.take_given(),
            HIDE | WM_CLOSE => self.hide(),
            QUIT => self.command(Command::Quit),
            UPDATE => self.postpone_update(),
            WM_CLIPBOARDUPDATE => {
                self.send(|| clipboard::read().map(Loaded::Clip));
            }
            TRAY if [NIN_SELECT, NIN_KEYSELECT].contains(&(lparam.0 as u32 & 0xFFFF)) => self.show(),
            _ if message == self.taskbar_created => {
                self.show_tray();
                windows_search::claim_keys(self.window, self.settings.hotkey);
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => self.hide(),
            LOADED => self.take_loaded(),
            CHECK_SETTINGS => self.reload_settings(),
            HOTKEY_PAUSE if wparam.0 == 1 => {
                // SAFETY: our own window and id.
                let _ = unsafe { UnregisterHotKey(Some(self.window), HOTKEY) };
                windows_search::release_keys(self.window);
            }
            HOTKEY_PAUSE => {
                let _ = self.register_hotkey();
            }
            WM_CHAR => self.character(wparam.0 as u16),
            // The hint of the selected row follows Ctrl and Shift.
            WM_KEYDOWN | WM_KEYUP if [VK_CONTROL.0, VK_SHIFT.0].contains(&(wparam.0 as u16)) => {
                if lparam.0 & (1 << 30) == 0 || message == WM_KEYUP {
                    self.draw();
                }
            }
            WM_KEYDOWN => self.key(VIRTUAL_KEY(wparam.0 as u16)),
            // Releasing Alt after the hotkey would otherwise enter a menu that does not exist.
            WM_SYSCOMMAND if wparam.0 & 0xFFF0 == SC_KEYMENU as usize => {}
            WM_MOUSEMOVE => self.hover(),
            WM_MOUSEWHEEL => {
                self.scroll(if (wparam.0 >> 16) as i16 > 0 { -2 } else { 2 });
            }
            WM_LBUTTONUP if self.over_gear(lparam.0 as i16, (lparam.0 >> 16) as i16) => {
                if self.shows_clips() {
                    self.clip_menu();
                } else {
                    self.command(Command::Settings);
                }
            }
            // This is where the kinds can be chosen.
            WM_RBUTTONUP if self.filter_at(lparam.0 as i16, (lparam.0 >> 16) as i16).is_some() => {
                self.hide();
                self.open_panel(Page::Look, None);
            }
            WM_RBUTTONUP if self.shows_clips() => {
                if let Some(index) = self.row_at((lparam.0 >> 16) as i16).filter(|_| !self.fixed) {
                    self.selected = index;
                    self.clip_menu();
                }
            }
            WM_LBUTTONUP => {
                if let Some(filter) = self.filter_at(lparam.0 as i16, (lparam.0 >> 16) as i16) {
                    // A second click takes it away again.
                    self.filter((self.search.filter != Some(filter)).then_some(filter));
                } else if let Some(index) = self.row_at((lparam.0 >> 16) as i16) {
                    self.selected = index;
                    let x = f32::from(lparam.0 as i16) / self.scale;
                    let link = self.renderer.as_ref().and_then(|renderer| renderer.link);
                    // The small picture leads to the large one as well.
                    let picture = self.rows[index].picture_key().is_some() && x < MARGIN + 16.0 + self.metrics.icon;
                    if link.is_some_and(|(from, to)| (from..to).contains(&x)) || picture {
                        if self.preview.is_some() {
                            self.close_preview();
                        } else {
                            self.open_preview();
                        }
                    } else {
                        self.pick();
                    }
                }
            }
            WM_TIMER => {
                self.caret = !self.caret;
                self.draw();
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                self.theme = Theme::current(self.settings.look);
                self.style_window();
                self.draw();
                return None;
            }
            WM_DEVICECHANGE if [DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE].contains(&(wparam.0 as u32)) => {
                if let Some(files) = &self.files {
                    files.drives_changed();
                }
                return None;
            }
            WM_DISPLAYCHANGE => {
                self.renderer = None;
                self.place();
                self.prepare();
                return None;
            }
            WM_DESTROY => {
                // SAFETY: ends the message loop of this thread.
                unsafe { PostQuitMessage(0) };
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Only a layered window can fade in, but such a window may lose the glass.
    fn allow_fading(&self) {
        // SAFETY: our own window.
        unsafe {
            let style = GetWindowLongPtrW(self.window, GWL_EXSTYLE);
            let layered = WS_EX_LAYERED.0 as isize;
            let wanted = if self.theme.glass { style & !layered } else { style | layered };
            if wanted != style {
                SetWindowLongPtrW(self.window, GWL_EXSTYLE, wanted);
            }
        }
    }

    fn style_window(&self) {
        style(self.window, self.theme.dark);
    }

    fn show_tray(&self) {
        // The benchmark has no icon of its own.
        if self.settings.tray && self.bench.is_none() {
            tray::show(self.window, TRAY, &format!("Flitbar ({})", self.settings.hotkey));
        } else {
            tray::hide(self.window);
        }
    }

    fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Open => self.show(),
            Choice::Settings => self.command(Command::Settings),
            Choice::Quit => self.command(Command::Quit),
        }
    }

    fn over_gear(&self, x: i16, y: i16) -> bool {
        let (x, y) = (f32::from(x) / self.scale, f32::from(y) / self.scale);
        let left = self.metrics.width - MARGIN - GEAR;
        (self.field.text().is_empty() || self.shows_clips())
            && (left..left + GEAR).contains(&x)
            && (0.0..self.metrics.bar).contains(&y)
    }

    fn move_on(&mut self) -> bool {
        let motion = &mut self.motion;
        let appears = self.preview.as_ref().is_some_and(|preview| preview.shown.is_moving());
        let moving = [motion.open, motion.height, motion.highlight, motion.rows].iter().any(Motion::is_moving);
        if !moving && !appears {
            motion.last = None;
            return false;
        }
        let now = Instant::now();
        // The first step is one frame long. After a pause the rest must not be skipped.
        let seconds = motion.last.replace(now).map_or(0.008, |last| (now - last).as_secs_f32().min(0.035));
        let resized = motion.open.step(seconds, 0.045, 0.01) | motion.height.step(seconds, 0.045, 0.5);
        let appears = self.preview.as_mut().is_some_and(|preview| preview.shown.step(seconds, 0.06, 0.01));
        let appears = appears | motion.rows.step(seconds, 0.05, 0.01);
        if motion.highlight.step(seconds, 0.03, 0.01) | appears {
            self.draw();
        }
        if resized {
            self.set_position();
        }
        true
    }

    fn register_hotkey(&self) -> std::result::Result<(), String> {
        let hotkey = self.settings.hotkey;
        windows_search::release_keys(self.window);
        // SAFETY: our own window and id; removing a hotkey that is not registered just fails.
        let result = unsafe {
            let _ = UnregisterHotKey(Some(self.window), HOTKEY);
            RegisterHotKey(Some(self.window), HOTKEY, modifiers(hotkey) | MOD_NOREPEAT, hotkey.key.into())
        };
        if self.bench.is_none() {
            windows_search::claim_keys(self.window, hotkey);
        }
        result.map_err(|_| {
            fill("Another app uses {}. Type \u{201C}settings\u{201D} to choose a different hotkey", &[&hotkey])
        })
    }

    /// Finds the screen with the mouse and puts the window in its upper third.
    fn place(&mut self) {
        let (work, scale, mouse) = screen();
        if scale != self.scale {
            self.scale = scale;
            self.renderer = None;
        }
        let RECT { left, top, right, bottom } = work;
        let width = (self.metrics.width * scale) as i32;
        self.origin = POINT { x: (left + right - width) / 2, y: top + (bottom - top) / 5 };
        self.mouse = mouse;
    }

    /// Computes the rows for the empty query and draws them while nobody waits for it.
    fn prepare(&mut self) {
        self.field.clear();
        self.update();
    }

    fn show(&mut self) {
        self.offer_menu();
        self.ask_selection();
        self.ask_windows();
        self.offer_update();
        self.place();
        self.caret = true;
        self.gear = false;
        self.motion.wanted = self.bench.is_none() && animations() && !card::is_dragging();
        self.allow_fading();
        if !self.visible {
            self.motion.open.jump(if self.motion.wanted { 0.0 } else { 1.0 });
            self.motion.open.go(1.0);
        }
        self.resize();
        self.draw();
        self.visible = true;
        // SAFETY: calls on our own window. The timer ends in `hide`.
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOW);
            let _ = SetForegroundWindow(self.window);
            let blink = GetCaretBlinkTime();
            if blink != u32::MAX && blink > 0 {
                SetTimer(Some(self.window), CARET, blink, None);
            }
            if let Some(bench) = &self.bench {
                let _ = DwmFlush();
                let _ = bench.send(Event::Shown(Instant::now()));
            }
            let _ = PostMessageW(Some(self.window), CHECK_SETTINGS, WPARAM(0), LPARAM(0));
        }
        if let Some(files) = &self.files {
            files.shown();
        }
        self.look_for_update();
        if self.scanned.elapsed() > RESCAN_AFTER {
            self.scan();
        }
    }

    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.menu_was_offered();
        self.selection_asked += 1;
        self.search.selection.clear();
        self.search.filter = None;
        self.filter_hover = None;
        // Next time they may be different.
        self.search.windows.clear();
        self.icons.retain(|key, _| !key.starts_with(catalog::PICTURE));
        self.icons_asked.retain(|key| !key.starts_with(catalog::PICTURE));
        if let Some(renderer) = &mut self.renderer {
            renderer.forget_pictures();
        }
        self.projects_asked.clear();
        self.hidden = Instant::now();
        // SAFETY: calls on our own window.
        unsafe {
            let _ = KillTimer(Some(self.window), CARET);
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        self.prepare();
    }

    /// Has to come before Flitbar takes the focus. The answer follows while the window already opens.
    fn ask_selection(&mut self) {
        if self.visible || self.bench.is_some() {
            return;
        }
        let Some(source) = selection::source() else { return };
        self.selection_asked += 1;
        let (number, sender, window) = (self.selection_asked, self.loaded.0.clone(), self.window.0 as isize);
        std::thread::spawn(move || {
            let items = selection::read(source);
            if !items.is_empty() && sender.send(Loaded::Selection(number, items)).is_ok() {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), LOADED, WPARAM(0), LPARAM(0)) };
            }
        });
    }

    /// Shows what can be done with the files from the right click menu.
    fn take_given(&mut self) {
        self.field.clear();
        self.search.filter = None;
        self.show();
        // Explorer said what is selected, so it does not have to be asked.
        self.selection_asked += 1;
        self.search.selection = context_menu::take();
        self.update();
    }

    /// Takes over which features are on.
    fn use_features(&mut self) {
        let on = self.settings.features.has(Feature::Clipboard) && self.bench.is_none();
        if on != self.search.features.has(Feature::Clipboard) {
            clipboard::listen(self.window, on);
            if on {
                // So the history does not begin empty.
                self.send(|| clipboard::read().map(Loaded::Clip));
            }
        }
        if !on {
            self.search.clips.clear();
        }
        self.search.features = self.settings.features.clone();
    }

    /// Finds something out on another thread and takes the answer like everything that is loaded.
    fn send(&self, job: impl FnOnce() -> Option<Loaded> + Send + 'static) {
        let (sender, window) = (self.loaded.0.clone(), self.window.0 as isize);
        std::thread::spawn(move || {
            if let Some(loaded) = job()
                && sender.send(loaded).is_ok()
            {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), LOADED, WPARAM(0), LPARAM(0)) };
            }
        });
    }

    fn ask_windows(&mut self) {
        if self.visible || self.bench.is_some() {
            return;
        }
        // SAFETY: only asks for the window in front.
        self.before = unsafe { GetForegroundWindow() };
        if self.settings.features.has(Feature::Switcher) {
            self.send(|| Some(Loaded::Windows(switcher::all())));
        }
    }

    /// Asks git about the repositories that are shown, once each time Flitbar is open.
    fn ask_projects(&mut self) {
        for row in &self.rows {
            if let Action::Repository(path) | Action::Start { path, .. } = &row.action
                && self.projects_asked.insert(path.clone())
            {
                let path = path.clone();
                self.send(move || {
                    let project = project::look(&path);
                    Some(Loaded::Project(path, project))
                });
            }
        }
    }

    /// At most once a day, and only when someone uses Flitbar.
    fn look_for_update(&self) {
        let Some(store) = self.store.as_ref().filter(|_| self.settings.updates.daily) else { return };
        if !store.update_due() {
            return;
        }
        let channel = self.settings.updates.channel.unwrap_or(update::version().channel());
        let (sender, window) = (self.loaded.0.clone(), self.window.0 as isize);
        std::thread::spawn(move || {
            if update::check(channel).is_some() && sender.send(Loaded::Update).is_ok() {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), LOADED, WPARAM(0), LPARAM(0)) };
            }
        });
    }

    fn offer_menu(&mut self) {
        self.search.offer_menu = self.store.is_some() && !self.settings.menu_offered && !context_menu::is_on();
    }

    /// Once is enough.
    fn menu_was_offered(&mut self) {
        let offer = |row: &Row| row.action == Action::Run(Command::ContextMenu(true));
        if !self.search.offer_menu || self.search.selection.is_empty() || !self.rows.iter().any(offer) {
            return;
        }
        self.settings.menu_offered = true;
        self.search.offer_menu = false;
        if let Some(store) = &self.store {
            let _ = store.save_settings(&self.settings);
            self.settings_seen = store.settings_changed();
        }
    }

    /// The search shows a newer version until someone has had enough of it.
    fn offer_update(&mut self) {
        let version = match update::status() {
            Status::Ready(release) => Some(release.version).filter(|version| self.postponed != Some(*version)),
            _ => None,
        };
        let changed = self.search.update != version;
        self.search.update = version;
        if changed && self.field.text().is_empty() && !self.visible {
            self.fill_rows();
        }
    }

    fn postpone_update(&mut self) {
        if let Status::Ready(release) = update::status() {
            self.postponed = Some(release.version);
        }
        self.offer_update();
    }

    fn start_files(&mut self) {
        let Some(store) = &self.store else { return };
        let (sender, window) = (self.loaded.0.clone(), self.window.0 as isize);
        let files = Files::start(store.index.clone(), move |number, hits| {
            if sender.send(Loaded::Files(number, hits)).is_ok() {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), LOADED, WPARAM(0), LPARAM(0)) };
            }
        });
        files.configure(&self.settings.files, Speed::Gentle);
        self.files = Some(files);
    }

    /// Starts the file search for the current text. Old results that still fit stay until the new ones come,
    /// so the list does not flicker.
    fn search_files(&mut self) {
        let Some(files) = self.files.as_ref().filter(|_| self.settings.files.enabled) else {
            return self.search.files.clear();
        };
        let text = self.field.text();
        let query = if text.starts_with(':') { None } else { FileQuery::new(text, &self.home) };
        match &query {
            Some(query) => self.search.files.retain(|hit| query.may_match(&hit.path)),
            None => self.search.files.clear(),
        }
        self.file_search = files.search(query);
    }

    fn load_file_icons(&mut self) {
        // Every program has an icon of its own, which adds up over weeks.
        const MOST: usize = 500;
        if self.icons_asked.len() > MOST {
            self.icons.retain(|key, _| !self.icons_asked.contains(key));
            self.icons_asked.clear();
        }
        let mut wanted = Vec::new();
        for row in &self.rows {
            if let (Some(path), Some(key)) = (row.path(), row.icon_key())
                && !path.is_empty()
                && self.icons_asked.insert(key.clone())
            {
                wanted.push((key, path.to_owned()));
            }
        }
        if self.settings.features.has(Feature::Preview) {
            let mut pictures = Vec::new();
            for row in &self.rows {
                let Some(key) = row.picture_key().filter(|key| !self.icons_asked.contains(key)) else { continue };
                self.icons_asked.insert(key.clone());
                if let Some(path) = row.path() {
                    pictures.push((key, path.to_owned()));
                } else if let Action::Paste(clip) = &row.action {
                    let (clip, size) = (clip.clone(), self.icon_size() as u32);
                    self.send(move || Some(Loaded::Icon(key, clipboard::small(&clip, size)?)));
                }
            }
            if !pictures.is_empty() {
                // On their own, so slow ones do not keep the icons waiting.
                let (window, sender) = (self.window.0 as isize, self.loaded.0.clone());
                catalog::load_icons(window, LOADED, self.icon_size(), pictures, sender);
            }
        }
        if !wanted.is_empty() {
            let (window, sender) = (self.window.0 as isize, self.loaded.0.clone());
            catalog::load_icons(window, LOADED, self.icon_size(), wanted, sender);
        }
    }

    fn icon_size(&self) -> i32 {
        (32.0 * self.scale.max(1.0)).round() as i32
    }

    fn scan(&mut self) {
        self.scanned = Instant::now();
        let size = self.icon_size();
        let known = self.icons.keys().cloned().collect();
        catalog::load(self.window.0 as isize, LOADED, size, known, self.loaded.0.clone());
    }

    fn take_loaded(&mut self) {
        let mut redraw = false;
        while let Ok(loaded) = self.loaded.1.try_recv() {
            match loaded {
                Loaded::Entries(entries) => {
                    self.search.entries = entries;
                    // New entries must not move the row someone is about to open.
                    redraw |= self.selected == 0;
                }
                Loaded::Icon(target, pixels) => {
                    redraw |= self.rows.iter().any(|row| row.icon_key().as_ref() == Some(&target));
                    self.icons.insert(target, pixels);
                }
                Loaded::Files(number, hits) => {
                    if number == self.file_search && self.search.files != hits {
                        self.search.files = hits;
                        redraw = true;
                    }
                }
                Loaded::Selection(number, items) => {
                    if number == self.selection_asked {
                        self.search.selection = items;
                        redraw = true;
                    }
                }
                Loaded::Windows(windows) => {
                    if self.visible {
                        self.search.windows = windows;
                        redraw |= !self.field.text().is_empty();
                    }
                }
                Loaded::Project(path, project) => {
                    if self.search.projects.get(&path) != Some(&project) {
                        self.search.projects.insert(path, project);
                        redraw = true;
                    }
                }
                Loaded::Preview(number, content) => {
                    if let Some(preview) = self.preview.as_mut().filter(|preview| preview.number == number) {
                        preview.content = Some(content);
                        if self.motion.wanted {
                            preview.shown.go(1.0);
                        } else {
                            preview.shown.jump(1.0);
                        }
                        self.draw();
                    }
                }
                Loaded::Blockers(found) => {
                    if self.visible && self.fixed {
                        match found {
                            Ok(found) => self.answer(blocker_rows(found, self.metrics.rows)),
                            Err(message) => self.note(&message),
                        }
                    }
                }
                Loaded::Clip(clip) => {
                    // It may have been switched off while the text was read.
                    if self.settings.features.has(Feature::Clipboard) {
                        self.search.clips.add(clip);
                        redraw |= !self.field.text().is_empty();
                    }
                }
                Loaded::Update => {
                    self.postponed = None;
                    self.offer_update();
                    redraw |= self.field.text().is_empty();
                }
                Loaded::Failed(message) => {
                    self.show();
                    self.note(&message);
                    return;
                }
            }
        }
        if redraw && self.preview.is_some() {
            self.draw();
        } else if redraw && self.armed.is_none() && !self.fixed {
            // Results that come late must not change what Enter opens once someone has moved the selection.
            let chosen = self.rows.get(self.selected).filter(|_| self.selected > 0).map(|row| row.action.clone());
            self.fill_rows();
            self.selected =
                chosen.and_then(|action| self.rows.iter().position(|row| row.action == action)).unwrap_or(0);
            self.resize();
            self.draw();
        }
    }

    fn reload_settings(&mut self) {
        let Some(store) = &self.store else { return };
        let changed = store.settings_changed();
        if changed == self.settings_seen {
            return;
        }
        self.settings_seen = changed;
        match store.load_settings() {
            Ok(settings) => self.apply(settings),
            Err(error) => self.note(&fill("Settings: {}", &[&error])),
        }
    }

    fn apply(&mut self, settings: Settings) {
        let hotkey_changed = settings.hotkey != self.settings.hotkey;
        let tray_changed = settings.tray != self.settings.tray;
        if let Some(files) = self.files.as_ref().filter(|_| settings.files != self.settings.files) {
            files.configure(&settings.files, Speed::Fast);
        }
        self.settings = settings;
        speak(self.settings.language);
        context_menu::follow_language();
        self.search.repository_hint = open::repository_hint(self.settings.editor.as_deref());
        self.use_features();
        self.metrics = Metrics::new(self.settings.look, self.settings.has_filters());
        self.theme = Theme::current(self.settings.look);
        self.renderer = None;
        self.style_window();
        self.place();
        self.update();
        if hotkey_changed || tray_changed {
            self.show_tray();
        }
        if hotkey_changed && let Err(message) = self.register_hotkey() {
            self.note(&message);
        }
    }

    fn note(&mut self, text: &str) {
        self.answer(vec![Row::note(text)]);
    }

    /// Shows rows that do not come from the text in the bar.
    fn answer(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.preview = None;
        self.fixed = true;
        self.armed = None;
        self.selected = 0;
        self.resize();
        self.draw();
    }

    fn fill_rows(&mut self) {
        self.rows = self.search.rows(self.field.text(), self.settings.start, self.metrics.rows, now());
        self.fixed = false;
        self.load_file_icons();
        if self.visible {
            self.ask_projects();
        }
    }

    fn update(&mut self) {
        self.armed = None;
        self.search.skip = 0;
        self.stepped = false;
        self.preview = None;
        self.selected = 0;
        self.search_files();
        self.fill_rows();
        self.resize();
        self.draw();
    }

    /// The window follows the number of rows, the highlight the first row or a jump of the selection.
    fn resize(&mut self) {
        let rows = if self.preview.is_some() { self.metrics.rows } else { self.rows.len() };
        let height = self.metrics.height(rows);
        if rows == 0 || !self.visible || !self.motion.wanted {
            // The next rows come in softly.
            self.motion.rows.jump(if self.motion.wanted && self.visible { 0.0 } else { 1.0 });
        } else {
            self.motion.rows.go(1.0);
        }
        if self.visible && self.motion.wanted {
            self.motion.height.go(height);
        } else {
            self.motion.height.jump(height);
        }
        self.motion.highlight.jump(self.selected as f32);
        self.set_position();
    }

    fn set_position(&self) {
        let open = self.motion.open.value;
        // It opens from slightly above.
        let top = self.origin.y - ((1.0 - open) * 10.0 * self.scale) as i32;
        let width = (self.metrics.width * self.scale).round() as i32;
        let height = (self.motion.height.value * self.scale).round() as i32;
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: our own window.
        unsafe {
            if !self.theme.glass {
                let alpha = (open * 255.0).round() as u8;
                let _ = SetLayeredWindowAttributes(self.window, Default::default(), alpha, LWA_ALPHA);
            }
            let _ = SetWindowPos(self.window, None, self.origin.x, top, width, height, flags);
        }
    }

    /// Shows what is inside the selected file, if it is one.
    fn open_preview(&mut self) -> bool {
        let source = match self.rows.get(self.selected).map(|row| &row.action) {
            Some(Action::File { path, .. } | Action::Repository(path)) => Source::File(path.clone()),
            Some(Action::Paste(clip)) => Source::Clip(clip.clone()),
            _ => return false,
        };
        if !self.settings.features.has(Feature::Preview) {
            return false;
        }
        let preview = Preview::new();
        let number = preview.number;
        let size = ((self.metrics.width * self.scale) as i32).min(1600);
        self.send(move || Some(Loaded::Preview(number, preview::load(number, &source, size)?)));
        self.preview = Some(preview);
        self.resize();
        self.draw();
        true
    }

    /// Moves a long list below its rows. `false` if there is nothing further that way.
    fn scroll(&mut self, by: isize) -> bool {
        if self.fixed || self.preview.is_some() {
            return false;
        }
        let most = self.search.found.saturating_sub(self.metrics.rows);
        let skip = self.search.skip.saturating_add_signed(by).min(most);
        if skip == self.search.skip {
            return false;
        }
        self.search.skip = skip;
        self.fill_rows();
        self.draw();
        true
    }

    /// Whether the rows are the history or its menu.
    fn shows_clips(&self) -> bool {
        matches!(self.rows.first(), Some(Row { action: Action::Paste(_) | Action::Forget(_), .. }))
    }

    /// Opens the menu of the history, or goes back from it.
    fn clip_menu(&mut self) {
        if self.fixed {
            return self.update();
        }
        let selected = match self.rows.get(self.selected).map(|row| &row.action) {
            Some(Action::Paste(clip)) => Some(clip.clone()),
            _ => None,
        };
        let rows = self.search.clip_menu(selected.as_deref());
        self.answer(rows);
    }

    fn forget(&mut self, what: Forget) {
        match what {
            Forget::One(id) => self.search.clips.remove(id),
            Forget::Pictures => self.search.clips.remove_pictures(),
            Forget::All => self.search.clips.clear(),
            Forget::SwitchOff => return self.switch(Feature::Clipboard, false),
        }
        self.update();
    }

    fn switch(&mut self, feature: Feature, on: bool) {
        let mut settings = self.settings.clone();
        settings.features.set(feature, on);
        if let Some(store) = &self.store {
            if let Err(error) = store.save_settings(&settings) {
                return self.note(&fill("Settings: {}", &[&error]));
            }
            self.settings_seen = store.settings_changed();
        }
        self.apply(settings);
    }

    /// Takes the selected entry out of the history.
    fn forget_clip(&mut self) -> bool {
        let Some(Row { action: Action::Paste(clip), .. }) = self.rows.get(self.selected) else { return false };
        self.search.clips.remove(clip.id);
        self.fill_rows();
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        self.resize();
        self.draw();
        true
    }

    fn close_preview(&mut self) {
        self.preview = None;
        self.resize();
        self.draw();
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        if self.motion.wanted {
            self.motion.highlight.go(index as f32);
        } else {
            self.motion.highlight.jump(index as f32);
        }
        self.draw();
    }

    fn draw(&mut self) {
        let (filters, more) = (self.filters(), self.shows_clips());
        // A lost graphics device shows up as an error; a new renderer fixes it.
        for _ in 0..2 {
            if self.renderer.is_none() {
                self.renderer = Renderer::new(self.window, &self.metrics, self.scale).ok();
            }
            let Some(renderer) = &mut self.renderer else { return };
            let (cursor, selection) = self.field.utf16();
            let selected = describe(&self.search.selection);
            let placeholder = selected.map(|name| fill("What to do with {}?", &[&name]));
            let row = self.rows.get(self.selected);
            let filters = filters.as_slice();
            // The preview takes the place of the other rows.
            let only = self.preview.is_some().then_some(self.selected);
            let view = View {
                text: self.field.text(),
                placeholder: if let Some(placeholder) = &placeholder {
                    placeholder
                } else if let Some(filter) = self.search.filter {
                    filter.placeholder()
                } else if self.settings.files.enabled {
                    tr("Search apps, projects and files")
                } else {
                    tr("Search apps and projects")
                },
                cursor,
                selection,
                caret: self.caret,
                rows: only.map_or(&self.rows[..], |only| &self.rows[only..=only]),
                selected: if only.is_some() { 0 } else { self.selected },
                highlight: if only.is_some() { 0.0 } else { self.motion.highlight.value },
                appear: self.motion.rows.value,
                preview: self.preview.as_ref(),
                filters,
                filter: self.search.filter,
                filter_hover: self.filter_hover,
                previews: self.settings.features.has(Feature::Preview),
                gear: self.gear,
                more,
                hint: row.map_or("", |row| row.hint_with(held(VK_CONTROL), held(VK_SHIFT))),
                metrics: &self.metrics,
                theme: &self.theme,
                icons: &self.icons,
            };
            if renderer.draw(&view).is_ok() {
                return;
            }
            self.renderer = None;
        }
    }

    fn character(&mut self, unit: u16) {
        let started = Instant::now();
        let units = match (self.surrogate.take(), unit) {
            (_, 0xD800..=0xDBFF) => {
                self.surrogate = Some(unit);
                return;
            }
            (Some(high), 0xDC00..=0xDFFF) => vec![high, unit],
            _ => vec![unit],
        };
        let text = String::from_utf16_lossy(&units);
        if text.chars().any(char::is_control) {
            return;
        }
        if text == " " {
            if self.preview.is_some() {
                return self.close_preview();
            }
            if self.stepped && self.open_preview() {
                return;
            }
        }
        self.field.insert(&text);
        self.caret = true;
        self.update();
        if let Some(bench) = &self.bench {
            let _ = bench.send(Event::Typed(started.elapsed()));
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        self.caret = true;
        let step = |by_word, by_character| if ctrl { by_word } else { by_character };
        match key {
            VK_TAB => {
                let filter = filter::next(&self.filters(), self.search.filter, shift);
                return self.filter(filter);
            }
            VK_ESCAPE | VK_LEFT | VK_RIGHT if self.preview.is_some() => return self.close_preview(),
            VK_RIGHT if !ctrl && !shift && self.field.at_end() && self.open_preview() => return,
            VK_APPS if self.shows_clips() => return self.clip_menu(),
            // Back from the menu to the history.
            VK_ESCAPE | VK_LEFT if self.fixed && self.shows_clips() => {}
            VK_ESCAPE | VK_BACK if self.field.text().is_empty() && self.search.filter.is_some() => {
                return self.filter(None);
            }
            VK_ESCAPE if self.field.text().is_empty() => return self.hide(),
            VK_ESCAPE => self.field.clear(),
            VK_RETURN => return self.pick(),
            VK_DOWN | VK_UP => return self.step(key == VK_DOWN),
            VK_DELETE if self.field.at_end() && self.forget_clip() => return,
            VK_BACK => self.field.delete(step(Move::WordLeft, Move::Left)),
            VK_DELETE => self.field.delete(step(Move::WordRight, Move::Right)),
            VK_OEM_COMMA if ctrl => return self.command(Command::Settings),
            VK_V if ctrl => self.field.insert(&open::paste(self.window).unwrap_or_default()),
            VK_X if ctrl && !self.field.selected().is_empty() => {
                if open::copy(self.window, self.field.selected()).is_ok() {
                    self.field.insert("");
                }
            }
            VK_C if ctrl => {
                let _ = open::copy(self.window, self.field.selected());
                return;
            }
            VK_LEFT => return self.go(step(Move::WordLeft, Move::Left), shift),
            VK_RIGHT => return self.go(step(Move::WordRight, Move::Right), shift),
            VK_HOME => return self.go(Move::Start, shift),
            VK_END => return self.go(Move::End, shift),
            VK_A if ctrl => {
                self.field.select_all();
                return self.draw();
            }
            _ => return,
        }
        self.update();
    }

    fn go(&mut self, to: Move, select: bool) {
        self.field.go(to, select);
        self.draw();
    }

    fn step(&mut self, down: bool) {
        if self.rows.is_empty() {
            // Down in the empty bar shows what was used most.
            self.rows = self.search.rows("", flitbar_core::settings::Start::Recent, self.metrics.rows, now());
            self.selected = 0;
            self.resize();
        } else {
            self.stepped = true;
            let count = self.rows.len();
            let next = |from: usize| (from + if down { 1 } else { count - 1 }) % count;
            let mut index = next(self.selected);
            if self.preview.is_none() {
                // A long list goes on beyond the last row.
                let by = if down { 1 } else { -1 };
                if self.selected == if down { count - 1 } else { 0 } && self.scroll(by) {
                    return;
                }
                return self.select(index);
            }
            // The preview goes from file to file.
            while !self.rows[index].can_preview() {
                index = next(index);
            }
            self.selected = index;
            self.open_preview();
            return;
        }
        self.draw();
    }

    /// The kinds shown below the bar.
    fn filters(&self) -> Vec<Filter> {
        if !self.settings.features.has(Feature::Filters) {
            return Vec::new();
        }
        let projects = self.search.entries.iter().any(|entry| entry.kind == catalog::Kind::Repository);
        let useful = |filter: &Filter| filter.is_useful(&self.settings.features, self.settings.files.enabled, projects);
        let shown = |filter: &Filter| !self.settings.hidden_filters.contains(filter);
        filter::ALL.into_iter().filter(shown).filter(useful).collect()
    }

    /// Searches only one kind of thing from now on, or everywhere again.
    fn filter(&mut self, filter: Option<Filter>) {
        self.search.filter = filter;
        self.caret = true;
        self.update();
    }

    fn filter_at(&self, x: i16, y: i16) -> Option<Filter> {
        let (x, y) = (f32::from(x) / self.scale, f32::from(y) / self.scale);
        let chips = &self.renderer.as_ref()?.chips;
        let inside = (self.metrics.bar..self.metrics.top()).contains(&y);
        chips.iter().find(|(_, from, to)| inside && (*from..*to).contains(&x)).map(|(filter, ..)| *filter)
    }

    fn row_at(&self, y: i16) -> Option<usize> {
        let y = f32::from(y) / self.scale - self.metrics.top() - crate::theme::FOOT / 2.0;
        let index = (y / self.metrics.row).floor();
        if self.preview.is_some() {
            return (index == 0.0).then_some(self.selected);
        }
        (index >= 0.0 && (index as usize) < self.rows.len()).then_some(index as usize)
    }

    fn hover(&mut self) {
        let mut mouse = POINT::default();
        // SAFETY: the out pointer is valid.
        let _ = unsafe { GetCursorPos(&mut mouse) };
        // Windows also reports a move when the window appears below a resting mouse.
        if mouse == self.mouse {
            return;
        }
        self.mouse = mouse;
        let gear = self.over_gear((mouse.x - self.origin.x) as i16, (mouse.y - self.origin.y) as i16);
        let filter = self.filter_at((mouse.x - self.origin.x) as i16, (mouse.y - self.origin.y) as i16);
        if gear != self.gear || filter != self.filter_hover {
            self.gear = gear;
            self.filter_hover = filter;
            self.draw();
        }
        let row = self.row_at((mouse.y - self.origin.y) as i16);
        if let Some(index) = row.filter(|&index| index != self.selected) {
            self.select(index);
        }
    }

    fn pick(&mut self) {
        let Some(row) = self.rows.get(self.selected).cloned() else { return };
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        let elevated = ctrl && shift;
        let editor = self.settings.editor.clone();
        match row.action.clone() {
            Action::Nothing => return,
            Action::Type(text) => {
                self.field.clear();
                self.field.insert(text);
                return self.update();
            }
            Action::ShowUpdate(_) => {
                self.hide();
                return self.open_panel(Page::Update, None);
            }
            action if needs_confirmation(&action) && self.armed.as_ref() != Some(&action) => {
                let end = matches!(action, Action::EndProcess { .. });
                let close = matches!(action, Action::CloseProgram(_));
                self.rows[self.selected].hint = match (end, close) {
                    (true, _) => tr("Press again to end it"),
                    (_, true) => tr("Press again to close it"),
                    _ => tr("Press again"),
                };
                self.armed = Some(action);
                return self.draw();
            }
            Action::EndProcess { port, id } => {
                let message = match ports::end_owner(port, id) {
                    Ok(()) => fill("Ended the process on port {}", &[&port]),
                    Err(error) => format!("Port {port}: {error}"),
                };
                self.armed = None;
                return self.note(&message);
            }
            Action::Copy(text) => {
                if let Err(error) = open::copy(self.window, &text) {
                    return self.note(&error.message());
                }
            }
            Action::Run(command) => return self.command(command),
            Action::System(task) => self.start(move || task.run()),
            Action::Window(open) if ctrl != shift => {
                switcher::focus(open.id);
                self.start(move || switcher::half(open.id, shift));
            }
            Action::Window(open) => switcher::focus(open.id),
            Action::Paste(clip) => {
                let copied = match &clip.content {
                    Content::Text(text) if shift && clipboard::kind(text) != clipboard::Kind::Text => {
                        let target = text.trim().to_owned();
                        self.start(move || open::shell(&target, false));
                        return self.hide();
                    }
                    Content::Files(paths) if shift => clipboard::put_paths(self.window, paths),
                    _ => clipboard::put(self.window, &clip),
                };
                if let Err(error) = copied {
                    return self.note(&error.message());
                }
                if !ctrl {
                    let before = self.before;
                    // SAFETY: a window that is gone makes the call fail.
                    let _ = unsafe { SetForegroundWindow(before) };
                    let before = before.0 as isize;
                    std::thread::spawn(move || clipboard::paste_into(before));
                }
            }
            Action::CloseProgram(blocker) => self.start(move || blockers::close(&blocker)),
            Action::Start { command, .. } if command.is_empty() => return,
            Action::Start { path, command } => self.start(move || open::run_project(&path, &command)),
            Action::Enable(feature) => {
                return self.switch(feature, true);
            }
            Action::Forget(what) => return self.forget(what),
            Action::Tool(Tool::Blockers) => {
                let paths: Vec<String> = self.search.selection.iter().map(|item| item.path.clone()).collect();
                self.note(tr("Asking Windows"));
                return self.send(move || Some(Loaded::Blockers(blockers::who(&paths))));
            }
            Action::Tool(Tool::CopyPath) => {
                let paths: Vec<&str> = self.search.selection.iter().map(|item| item.path.as_str()).collect();
                if let Err(error) = open::copy(self.window, &paths.join("\r\n")) {
                    return self.note(&error.message());
                }
            }
            Action::Tool(tool) => {
                let items = self.search.selection.clone();
                let look = self.settings.look;
                let shown = if tool == Tool::Shelf {
                    card::put(look, items)
                } else {
                    let title = format!("{}: {}", tr(tool.name()), describe(&items).unwrap_or_default());
                    card::work(look, title, items.len(), move |step| tools::run(tool, &items, step))
                };
                if let Err(error) = shown {
                    return self.note(&error.message());
                }
            }
            Action::App(target) => {
                self.start(move || open::shell(&format!(r"shell:AppsFolder\{target}"), elevated));
            }
            Action::Repository(path) if ctrl => self.start(move || open::terminal(&path)),
            Action::Repository(path) if shift => self.start(move || open::shell(&path, false)),
            Action::Repository(path) => self.start(move || open::repository(&path, editor.as_deref())),
            Action::File { path, folder: true } if ctrl => self.start(move || open::terminal(&path)),
            Action::File { path, folder: false } if ctrl => {
                if let Err(error) = open::copy(self.window, &path) {
                    return self.note(&error.message());
                }
            }
            Action::File { path, .. } if shift => self.start(move || open::reveal(&path)),
            Action::File { path, .. } => self.start(move || open::shell(&path, false)),
            Action::Web(text) => self.start(move || open::shell(&open::web_search(&text), false)),
        }
        if let Some(id) = row.id() {
            self.search.history.record(self.field.text(), id, now());
            if let Some(store) = &self.store {
                let _ = store.save_history(&self.search.history);
            }
        }
        self.hide();
    }

    /// Runs something that may take a while and reports a failure in the window.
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

    fn open_panel(&mut self, page: Page, problem: Option<String>) {
        let (Some(store), Some(files)) = (self.store.clone(), self.files.clone()) else { return };
        if let Err(error) = panel::open(self.window, store, files, page, problem) {
            self.show();
            self.note(&error.message());
        }
    }

    fn command(&mut self, command: Command) {
        let mut settings = self.settings.clone();
        match command {
            Command::Look(look) => settings.look = look,
            Command::Start(start) => settings.start = start,
            Command::Settings => {
                self.hide();
                return self.open_panel(Page::General, None);
            }
            Command::Features => {
                self.hide();
                return self.open_panel(Page::Features, None);
            }
            Command::Taskbar => {
                self.hide();
                return self.open_panel(Page::Taskbar, None);
            }
            Command::Clipboard => {
                self.field.clear();
                return self.filter(Some(Filter::Clipboard));
            }
            Command::ClearClipboard => {
                self.search.clips.clear();
                self.field.clear();
                return self.note(tr("The clipboard history is empty now"));
            }
            Command::Shelf => {
                if let Err(error) = card::open(settings.look) {
                    return self.note(&error.message());
                }
                return self.hide();
            }
            Command::IndexAgain => {
                let Some(files) = self.files.as_ref().filter(|_| settings.files.enabled) else {
                    self.hide();
                    return self.open_panel(Page::Files, None);
                };
                files.rebuild();
                self.field.clear();
                return self.note(tr("Reading your drives again. You can go on searching"));
            }
            Command::ContextMenu(on) => {
                let message = match context_menu::set(self.window, on) {
                    Ok(()) if on => tr("Right click a file, then \u{201C}With Flitbar\u{201D}").to_owned(),
                    Ok(()) => tr("Flitbar is no longer in the right click menu").to_owned(),
                    Err(error) => fill("Right click menu: {}", &[&error]),
                };
                self.field.clear();
                self.offer_menu();
                return self.note(&message);
            }
            Command::Autostart(on) => {
                let message = match autostart::set(on) {
                    Ok(()) if on => tr("Flitbar now starts with Windows").to_owned(),
                    Ok(()) => tr("Flitbar no longer starts with Windows").to_owned(),
                    Err(error) => fill("Start with Windows: {}", &[&error]),
                };
                self.field.clear();
                return self.note(&message);
            }
            Command::Quit => {
                tray::hide(self.window);
                // SAFETY: our own window on its own thread. `WM_DESTROY` arrives while `App` is in use,
                // so the loop is ended here.
                unsafe {
                    let _ = DestroyWindow(self.window);
                    PostQuitMessage(0);
                }
                return;
            }
        }
        if let Some(store) = &self.store {
            if settings != self.settings
                && let Err(error) = store.save_settings(&settings)
            {
                return self.note(&fill("Settings: {}", &[&error]));
            }
            self.settings_seen = store.settings_changed();
        }
        self.field.clear();
        self.apply(settings);
    }
}

/// The screen with the mouse: its area without the taskbar, its scale, and where the mouse is.
pub fn screen() -> (RECT, f32, POINT) {
    let mut mouse = POINT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: all out pointers are valid. On failure the values above stay.
    unsafe {
        let _ = GetCursorPos(&mut mouse);
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    (info.rcWork, dpi as f32 / 96.0, mouse)
}

/// Round corners, a shadow, and the colours of Windows around a window without a frame.
pub fn style(window: HWND, dark: bool) {
    let set = |attribute: DWMWINDOWATTRIBUTE, value: i32| {
        // SAFETY: every attribute used here is a 4 byte value. Older builds refuse unknown ones.
        let _ = unsafe { DwmSetWindowAttribute(window, attribute, (&raw const value).cast(), 4) };
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark.into());
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
    set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0);
    set(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
    let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    // SAFETY: `margins` is valid for the call.
    let _ = unsafe { DwmExtendFrameIntoClientArea(window, &margins) };
}

pub fn modifiers(hotkey: Hotkey) -> HOT_KEY_MODIFIERS {
    let all = [(hotkey.ctrl, MOD_CONTROL), (hotkey.alt, MOD_ALT), (hotkey.shift, MOD_SHIFT), (hotkey.win, MOD_WIN)];
    let held = all.iter().filter(|(held, _)| *held);
    held.fold(HOT_KEY_MODIFIERS(0), |sum, (_, modifier)| sum | *modifier)
}

fn held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no pointers involved.
    unsafe { GetKeyState(key.0.into()) < 0 }
}

/// Whether Enter has to be pressed twice.
/// Uses the chosen language, or else the one of Windows.
pub fn speak(chosen: Option<Language>) {
    // SAFETY: only asks. The lower ten bits are the language, the others the country.
    let german = unsafe { GetUserDefaultUILanguage() } & 0x3FF == LANG_GERMAN as u16;
    language::choose(chosen.unwrap_or(if german { Language::German } else { Language::English }));
}

fn needs_confirmation(action: &Action) -> bool {
    match action {
        Action::EndProcess { .. } | Action::CloseProgram(_) => true,
        Action::System(task) => task.needs_confirmation(),
        _ => false,
    }
}

fn game_running() -> bool {
    // SAFETY: no pointers involved.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}
