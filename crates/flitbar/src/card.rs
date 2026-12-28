//! The card in the corner of the screen: what Flitbar is working on, and the shelf for files.
//!
//! It never takes the focus, and it is gone as soon as it has nothing to show.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use flitbar_core::language::{fill, tr};
use flitbar_core::motion::Motion;
use flitbar_core::settings::Look;
use flitbar_core::tools::{Item, split};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, POINTL, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IBindCtx, IDataObject,
    TYMED_HGLOBAL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropSource, IDropTarget,
    IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{
    ABM_NEW, ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA, BHID_DataObject, CLSID_DragDropHelper, DragQueryFileW, HDROP,
    IDropTargetHelper, SHAppBarMessage, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Ref, Result, implement, w};

use crate::canvas::{Canvas, width};
use crate::catalog::{self, Loaded, Pixels, icon_key};
use crate::theme::Theme;
use crate::window::{animations, screen, style};

const CLASS: PCWSTR = w!("FlitbarCard");
/// Something waits in one of the channels.
const NEWS: u32 = WM_APP;
/// From the taskbar, for example when an app fills the screen.
const TASKBAR: u32 = WM_APP + 1;
const TIDY: usize = 1;

const DONE_STAYS: Duration = Duration::from_millis(1800);
/// Long enough to read why.
const FAILED_STAYS: Duration = Duration::from_secs(10);

// Sizes in device independent pixels.
const WIDTH: f32 = 320.0;
const GAP: f32 = 16.0;
const PAD: f32 = 14.0;
const JOB: f32 = 62.0;
const HEAD: f32 = 42.0;
const EMPTY: f32 = 92.0;
const ITEM: f32 = 38.0;
const ALL: f32 = 42.0;
const FOOT: f32 = 8.0;
const ICON: f32 = 20.0;
const BUTTON: f32 = 34.0;
const MOST_JOBS: usize = 4;
const MOST_ITEMS: usize = 6;

type Outcome = std::result::Result<(), String>;

enum State {
    /// A question with "yes" on the left and "later" on the right. The window gets the message for a yes.
    Offer(HWND, u32),
    Running,
    Done(Instant),
    Failed(Instant, String),
}

struct Job {
    id: u64,
    title: String,
    done: usize,
    total: usize,
    bar: Motion,
    state: State,
}

enum News {
    /// So many parts of a job are done.
    Step(u64, usize),
    End(u64, Outcome),
}

/// What is on the card, enough to know where everything is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Plan {
    jobs: usize,
    shelf: bool,
    items: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Spot {
    #[default]
    Nothing,
    Job(usize),
    /// Everything on the shelf.
    All,
    /// A row, counted from the first one shown.
    Item(usize),
    Remove(usize),
    Close,
}

impl Plan {
    fn shown(self) -> usize {
        self.items.min(MOST_ITEMS)
    }

    fn shelf_top(self) -> f32 {
        self.jobs as f32 * JOB
    }

    fn height(self) -> f32 {
        let shelf = match (self.shelf, self.items) {
            (false, _) => return self.shelf_top(),
            (true, 0) => EMPTY,
            (true, 1) => ITEM,
            (true, _) => self.shown() as f32 * ITEM + ALL,
        };
        self.shelf_top() + HEAD + shelf + FOOT
    }

    fn spot(self, x: f32, y: f32) -> Spot {
        if !(0.0..WIDTH).contains(&x) || !(0.0..self.height()).contains(&y) {
            return Spot::Nothing;
        }
        if y < self.shelf_top() {
            return Spot::Job((y / JOB) as usize);
        }
        let y = y - self.shelf_top();
        let button = x >= WIDTH - 8.0 - BUTTON;
        if y < HEAD {
            return match (button, self.items) {
                (true, _) => Spot::Close,
                (false, 0) => Spot::Nothing,
                (false, _) => Spot::All,
            };
        }
        let row = ((y - HEAD) / ITEM) as usize;
        match row {
            _ if self.items == 0 => Spot::Nothing,
            row if row < self.shown() && button => Spot::Remove(row),
            row if row < self.shown() => Spot::Item(row),
            _ if self.items > 1 => Spot::All,
            _ => Spot::Nothing,
        }
    }
}

/// Adds what is not on the shelf yet. Windows does not tell capital letters apart.
fn add(shelf: &mut Vec<Item>, items: Vec<Item>) {
    for item in items {
        let name = item.path.to_lowercase();
        if !shelf.iter().any(|known| known.path.to_lowercase() == name) {
            shelf.push(item);
        }
    }
}

struct Face {
    canvas: Canvas,
    title: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    message: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    bitmaps: HashMap<String, ID2D1Bitmap1>,
}

impl Face {
    fn new(window: HWND, scale: f32) -> Result<Self> {
        let most = Plan { jobs: MOST_JOBS, shelf: true, items: MOST_ITEMS };
        let canvas = Canvas::new(window, WIDTH, most.height(), scale)?;
        let title = canvas.format("Segoe UI Variable Text", 13.5)?;
        let detail = canvas.format("Segoe UI Variable Text", 12.0)?;
        let message = canvas.format("Segoe UI Variable Text", 12.0)?;
        let glyph = canvas.format("Segoe Fluent Icons", 12.0)?;
        canvas.trim(&title)?;
        canvas.trim(&message)?;
        canvas.wrap(&message)?;
        canvas.center(&glyph)?;
        Ok(Self { canvas, title, detail, message, glyph, bitmaps: HashMap::new() })
    }

    fn glyph(&self, glyph: &str, left: f32, top: f32, size: (f32, f32), color: D2D1_COLOR_F) -> Result<()> {
        self.canvas.text_at(&self.canvas.layout(glyph, &self.glyph, size.0, size.1)?, left, top, color);
        Ok(())
    }
}

struct Card {
    window: HWND,
    look: Look,
    theme: Theme,
    face: Option<Face>,
    scale: f32,
    work: RECT,
    jobs: Vec<Job>,
    last_id: u64,
    shelf: Vec<Item>,
    /// Opened by hand, so it also stays while it is empty.
    opened: bool,
    visible: bool,
    /// An app fills the screen, so the card keeps out of the way.
    covered: bool,
    /// Files are held above it.
    offered: bool,
    hover: Spot,
    /// Whether the mouse is in the right half.
    right: bool,
    pressed: Option<(Spot, POINT)>,
    fade: Motion,
    /// Where the light on the bars is, from 0 to 1.
    sweep: f32,
    moving: bool,
    last: Option<Instant>,
    news: (Sender<News>, Receiver<News>),
    loaded: (Sender<Loaded>, Receiver<Loaded>),
    icons: HashMap<String, Pixels>,
}

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    /// Draws the picture of the files at the mouse, as Explorer does. Comes with the window of the card.
    static HELPER: RefCell<Option<(HWND, IDropTargetHelper)>> = const { RefCell::new(None) };
}

/// While something is dragged from the shelf, Windows runs the message loop and nothing here can move.
pub fn is_dragging() -> bool {
    DRAGGING.get()
}

/// Runs `job` on a thread of its own and shows how far it is. It gets a function to report finished parts with.
pub fn work(
    look: Look,
    title: String,
    total: usize,
    job: impl FnOnce(&dyn Fn(usize)) -> Outcome + Send + 'static,
) -> Result<()> {
    with(look, |card| {
        card.last_id += 1;
        let id = card.last_id;
        card.jobs.push(Job { id, title, done: 0, total, bar: Motion::at(0.0), state: State::Running });
        let (sender, window) = (card.news.0.clone(), card.window.0 as isize);
        std::thread::spawn(move || {
            let tell = |news| {
                if sender.send(news).is_ok() {
                    // SAFETY: posting to a window that is gone fails without side effects.
                    let _ = unsafe { PostMessageW(Some(HWND(window as _)), NEWS, WPARAM(0), LPARAM(0)) };
                }
            };
            let result = job(&|done| tell(News::Step(id, done)));
            tell(News::End(id, result));
        });
        card.refresh();
    })
}

/// Asks something. A yes posts `message` to `window`, anything else just takes the question away.
pub fn offer(look: Look, title: String, window: HWND, message: u32) -> Result<()> {
    with(look, |card| {
        // The same question twice helps nobody.
        card.jobs.retain(|job| !matches!(job.state, State::Offer(..)));
        card.last_id += 1;
        let (id, state) = (card.last_id, State::Offer(window, message));
        card.jobs.push(Job { id, title, done: 0, total: 0, bar: Motion::at(0.0), state });
        card.refresh();
    })
}

/// Puts files on the shelf. Only their paths are kept, the files stay where they are.
pub fn put(look: Look, items: Vec<Item>) -> Result<()> {
    with(look, |card| card.put(items))
}

/// Shows the shelf, also if it is empty.
pub fn open(look: Look) -> Result<()> {
    with(look, |card| {
        card.opened = true;
        card.refresh();
    })
}

/// Draws the next step of everything that moves. `false` when all is at rest.
pub fn move_on() -> bool {
    CARD.with(|card| card.try_borrow_mut().is_ok_and(|mut card| card.as_mut().is_some_and(Card::move_on)))
}

/// Lets go of the window and its graphics when Flitbar ends.
pub fn discard() {
    if let Some(mut card) = CARD.take() {
        card.hide();
        let window = card.window;
        drop(card);
        // SAFETY: our own window. `OleUninitialize` matches the call in `with`, all COM objects are gone.
        unsafe {
            let _ = RevokeDragDrop(window);
            drop(HELPER.take());
            let _ = DestroyWindow(window);
            OleUninitialize();
        }
    }
}

/// The card is only created when it is needed for the first time.
fn with(look: Look, job: impl FnOnce(&mut Card)) -> Result<()> {
    if CARD.with(|card| card.try_borrow().is_ok_and(|card| card.is_none())) {
        // SAFETY: balanced in `discard`, or right here if there will be no card.
        unsafe { OleInitialize(None)? };
        let created = create_window().and_then(|window| {
            // SAFETY: OLE is initialised, and the window lives until `discard` revokes the target.
            unsafe {
                HELPER
                    .set(CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok().map(|h| (window, h)));
                let target: IDropTarget = Target.into();
                RegisterDragDrop(window, &target)?;
            }
            Ok(window)
        });
        let window = match created {
            Ok(window) => window,
            Err(error) => {
                // SAFETY: see above.
                unsafe { OleUninitialize() };
                return Err(error);
            }
        };
        CARD.set(Some(Card::new(window, look)));
    }
    CARD.with(|card| {
        if let Ok(mut card) = card.try_borrow_mut()
            && let Some(card) = card.as_mut()
        {
            if card.look != look {
                card.look = look;
                card.theme = Theme::solid(look);
            }
            job(card);
        }
    });
    Ok(())
}

fn create_window() -> Result<HWND> {
    // SAFETY: the class name and procedure live for the whole program. Registering twice fails harmlessly.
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
        RegisterClassExW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            w!("Flitbar shelf"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        Ok(window)
    }
}

enum After {
    Done(isize),
    /// Has to happen while the card is not in use, because it runs a message loop of its own.
    Drag(Vec<String>),
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let after = CARD.with(|card| card.try_borrow_mut().ok()?.as_mut()?.handle(message, wparam, lparam));
    match after {
        Some(After::Done(value)) => LRESULT(value),
        Some(After::Drag(paths)) => {
            drag(window, &paths);
            LRESULT(0)
        }
        // SAFETY: forwards exactly what Windows passed in.
        None => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Takes files off the shelf into another window. Returns when the mouse button is up.
fn drag(window: HWND, paths: &[String]) {
    DRAGGING.set(true);
    let result = data(paths).and_then(|data| {
        // SAFETY: OLE is initialised on this thread. Without a source of our own Windows brings one, which also
        // shows a picture of the files. Only copying is offered, so nothing can disappear.
        unsafe { SHDoDragDrop(Some(window), &data, None::<&IDropSource>, DROPEFFECT_COPY) }
    });
    DRAGGING.set(false);
    CARD.with(|card| {
        if let Ok(mut card) = card.try_borrow_mut()
            && let Some(card) = card.as_mut()
        {
            // Files that are gone cannot be dragged any more, not even one by one.
            let taken = result.is_ok_and(|effect| effect != DROPEFFECT_NONE);
            card.shelf
                .retain(|item| !paths.contains(&item.path) || (!taken && std::path::Path::new(&item.path).exists()));
            card.opened &= !(taken && card.shelf.is_empty());
            card.hover = Spot::Nothing;
            card.refresh();
        }
    });
}

/// Files from any folders as the clipboard and drag and drop know them. Those that are gone are left out.
fn data(paths: &[String]) -> Result<IDataObject> {
    let mut lists = Vec::new();
    for path in paths {
        let mut list = std::ptr::null_mut();
        // SAFETY: the out pointer is valid, the list is freed below.
        if unsafe { SHParseDisplayName(&HSTRING::from(path), None, &mut list, 0, None) }.is_ok() {
            lists.push(list);
        }
    }
    let constant: Vec<_> = lists.iter().map(|list| list.cast_const()).collect();
    // SAFETY: the lists came from the shell, live through the call and are freed once.
    unsafe {
        let data = SHCreateShellItemArrayFromIDLists(&constant)
            .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_DataObject));
        lists.into_iter().for_each(|list| CoTaskMemFree(Some(list.cast())));
        data
    }
}

/// The files in something that is dragged. Pictures from a website, for example, have none.
fn files(data: &IDataObject) -> Vec<Item> {
    // SAFETY: the medium is released once, and only read as what was asked for.
    unsafe {
        let Ok(mut medium) = data.GetData(&FILES) else { return Vec::new() };
        let drop = HDROP(medium.u.hGlobal.0);
        let items = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|index| {
                let mut name = vec![0u16; DragQueryFileW(drop, index, None) as usize + 1];
                let length = DragQueryFileW(drop, index, Some(&mut name)) as usize;
                let path = String::from_utf16_lossy(&name[..length]);
                Item { folder: std::path::Path::new(&path).is_dir(), path }
            })
            .collect();
        ReleaseStgMedium(&mut medium);
        items
    }
}

const FILES: FORMATETC = FORMATETC {
    cfFormat: CF_HDROP.0,
    ptd: std::ptr::null_mut(),
    dwAspect: DVASPECT_CONTENT.0,
    lindex: -1,
    tymed: TYMED_HGLOBAL.0 as u32,
};

/// Lets files be dropped on the card.
#[implement(IDropTarget)]
struct Target;

/// Without the helper the picture is missing, everything else works.
fn help(job: impl FnOnce(HWND, &IDropTargetHelper) -> Result<()>) {
    HELPER.with_borrow(|helper| {
        if let Some((window, helper)) = helper {
            let _ = job(*window, helper);
        }
    });
}

impl Target {
    /// Never moves, so the program they come from does not delete them.
    fn choose(allowed: DROPEFFECT) -> DROPEFFECT {
        let offered = CARD.with(|card| card.try_borrow().is_ok_and(|card| card.as_ref().is_some_and(|c| c.offered)));
        [DROPEFFECT_COPY, DROPEFFECT_LINK]
            .into_iter()
            .find(|&effect| offered && allowed.contains(effect))
            .unwrap_or(DROPEFFECT_NONE)
    }

    fn offer(offered: bool) {
        CARD.with(|card| {
            if let Ok(mut card) = card.try_borrow_mut()
                && let Some(card) = card.as_mut()
                && card.offered != offered
            {
                card.offered = offered;
                card.draw();
            }
        });
    }
}

// The calls below get valid pointers from OLE.
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let data = data.ok()?;
        // SAFETY: a call on a live object, and `effect` is valid.
        unsafe {
            Target::offer(!is_dragging() && data.QueryGetData(&FILES).is_ok());
            *effect = Target::choose(*effect);
            help(|window, helper| helper.DragEnter(window, data, &POINT { x: point.x, y: point.y }, *effect));
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: `effect` is valid.
        unsafe {
            *effect = Target::choose(*effect);
            help(|_, helper| helper.DragOver(&POINT { x: point.x, y: point.y }, *effect));
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        Target::offer(false);
        // SAFETY: a call without pointers.
        help(|_, helper| unsafe { helper.DragLeave() });
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let data = data.ok()?;
        // SAFETY: `effect` is valid.
        let chosen = unsafe {
            *effect = Target::choose(*effect);
            help(|_, helper| helper.Drop(data, &POINT { x: point.x, y: point.y }, *effect));
            *effect
        };
        Target::offer(false);
        if chosen != DROPEFFECT_NONE {
            let items = files(data);
            CARD.with(|card| {
                if let Ok(mut card) = card.try_borrow_mut()
                    && let Some(card) = card.as_mut()
                {
                    card.put(items);
                }
            });
        }
        Ok(())
    }
}

impl Card {
    fn new(window: HWND, look: Look) -> Self {
        Self {
            window,
            look,
            theme: Theme::solid(look),
            face: None,
            scale: 1.0,
            work: RECT::default(),
            jobs: Vec::new(),
            last_id: 0,
            shelf: Vec::new(),
            opened: false,
            visible: false,
            covered: false,
            offered: false,
            hover: Spot::Nothing,
            right: false,
            pressed: None,
            fade: Motion::at(0.0),
            sweep: 0.0,
            moving: false,
            last: None,
            news: channel(),
            loaded: channel(),
            icons: HashMap::new(),
        }
    }

    fn plan(&self) -> Plan {
        let shelf = self.opened || !self.shelf.is_empty();
        Plan { jobs: self.jobs.len().min(MOST_JOBS), shelf, items: self.shelf.len() }
    }

    fn handle(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<After> {
        match message {
            NEWS => self.take_news(),
            WM_MOUSEACTIVATE => return Some(After::Done(MA_NOACTIVATE as isize)),
            WM_TIMER => self.tidy(),
            TASKBAR if wparam.0 == ABN_FULLSCREENAPP as usize => {
                self.covered = lparam.0 != 0;
                let how = if self.covered { SW_HIDE } else { SW_SHOWNOACTIVATE };
                if self.visible {
                    // SAFETY: our own window.
                    let _ = unsafe { ShowWindow(self.window, how) };
                }
            }
            WM_MOUSEMOVE => {
                let point = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
                if let Some((spot, start)) = self.pressed {
                    // SAFETY: no pointers involved.
                    let far = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
                    if (point.x - start.x).abs() > far.0 || (point.y - start.y).abs() > far.1 {
                        let paths = self.paths(spot);
                        if !paths.is_empty() {
                            self.release();
                            return Some(After::Drag(paths));
                        }
                    }
                }
                let right = point.x as f32 / self.scale > WIDTH / 2.0;
                if right != self.right {
                    self.right = right;
                    self.hover = Spot::Nothing;
                }
                self.point_at(self.spot(point));
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.window,
                    dwHoverTime: 0,
                };
                // SAFETY: `track` is valid for the call.
                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
            WM_MOUSELEAVE => self.point_at(Spot::Nothing),
            WM_LBUTTONDOWN => {
                let point = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
                self.pressed = Some((self.spot(point), point));
                // SAFETY: our own window.
                unsafe { SetCapture(self.window) };
            }
            WM_LBUTTONUP => {
                let point = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
                let pressed = self.pressed;
                self.release();
                if let Some((spot, _)) = pressed.filter(|(spot, _)| *spot == self.spot(point)) {
                    self.click(spot);
                }
            }
            WM_CAPTURECHANGED => self.pressed = None,
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_DISPLAYCHANGE => {
                self.theme = Theme::solid(self.look);
                if self.visible {
                    self.place();
                    self.draw();
                }
                return None;
            }
            _ => return None,
        }
        Some(After::Done(0))
    }

    fn release(&mut self) {
        self.pressed = None;
        // SAFETY: no pointers involved. `WM_CAPTURECHANGED` arrives while the card is in use and is skipped.
        let _ = unsafe { ReleaseCapture() };
    }

    fn spot(&self, point: POINT) -> Spot {
        self.plan().spot(point.x as f32 / self.scale, point.y as f32 / self.scale)
    }

    fn point_at(&mut self, spot: Spot) {
        if spot != self.hover {
            self.hover = spot;
            self.draw();
        }
    }

    /// The newest files are shown, all others come along with `All`.
    fn first_shown(&self) -> usize {
        self.shelf.len() - self.plan().shown()
    }

    fn paths(&self, spot: Spot) -> Vec<String> {
        let items = match spot {
            Spot::All => &self.shelf[..],
            Spot::Item(row) => self.shelf.get(self.first_shown() + row).map_or(&[][..], std::slice::from_ref),
            _ => &[],
        };
        items.iter().map(|item| item.path.clone()).collect()
    }

    fn click(&mut self, spot: Spot) {
        match spot {
            Spot::Close => {
                self.shelf.clear();
                self.opened = false;
            }
            Spot::Remove(row) => {
                let index = self.first_shown() + row;
                if index < self.shelf.len() {
                    self.shelf.remove(index);
                }
            }
            Spot::Job(index) if matches!(self.jobs.get(index), Some(Job { state: State::Offer(..), .. })) => {
                if let State::Offer(window, message) = self.jobs.remove(index).state
                    && !self.right
                {
                    // SAFETY: posting to a window that is gone fails without side effects.
                    let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
                }
            }
            Spot::Job(index) if self.jobs.get(index).is_some_and(|job| !matches!(job.state, State::Running)) => {
                self.jobs.remove(index);
            }
            _ => return,
        }
        self.refresh();
    }

    fn put(&mut self, items: Vec<Item>) {
        add(&mut self.shelf, items);
        let mut wanted: Vec<(String, String)> = Vec::new();
        for item in &self.shelf {
            let key = icon_key(&item.path, item.folder);
            if !self.icons.contains_key(&key) && !wanted.iter().any(|(known, _)| *known == key) {
                wanted.push((key, item.path.clone()));
            }
        }
        self.refresh();
        if !wanted.is_empty() {
            let size = (ICON * self.scale).round() as i32;
            catalog::load_icons(self.window.0 as isize, NEWS, size, wanted, self.loaded.0.clone());
        }
    }

    fn take_news(&mut self) {
        while let Ok(loaded) = self.loaded.1.try_recv() {
            if let Loaded::Icon(key, pixels) = loaded {
                self.icons.insert(key, pixels);
            }
        }
        while let Ok(news) = self.news.1.try_recv() {
            let (News::Step(id, _) | News::End(id, _)) = news;
            let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else { continue };
            match news {
                News::Step(_, done) => {
                    job.done = done.min(job.total);
                    job.bar.go(job.done as f32 / job.total.max(1) as f32);
                }
                News::End(_, Ok(())) => {
                    job.bar.go(1.0);
                    job.state = State::Done(Instant::now());
                }
                News::End(_, Err(message)) => job.state = State::Failed(Instant::now(), message),
            }
            if !animations() {
                job.bar.jump(job.bar.target());
            }
            // SAFETY: our own window. The timer ends in `tidy`.
            unsafe { SetTimer(Some(self.window), TIDY, 200, None) };
        }
        self.draw();
    }

    /// Takes finished jobs off the card after a while.
    fn tidy(&mut self) {
        let before = self.jobs.len();
        self.jobs.retain(|job| match &job.state {
            State::Running | State::Offer(..) => true,
            State::Done(since) => since.elapsed() < DONE_STAYS,
            State::Failed(since, _) => since.elapsed() < FAILED_STAYS,
        });
        if self.jobs.iter().all(|job| matches!(job.state, State::Running | State::Offer(..))) {
            // SAFETY: our own window.
            let _ = unsafe { KillTimer(Some(self.window), TIDY) };
        }
        if self.jobs.len() != before {
            self.refresh();
        }
    }

    /// Shows, resizes or hides the card after something on it changed.
    fn refresh(&mut self) {
        self.moving = animations();
        if self.plan().height() == 0.0 {
            // What is on it stays until it has faded.
            self.fade.go(0.0);
            if !self.moving {
                self.hide();
            }
            return;
        }
        self.fade.go(1.0);
        if !self.moving {
            self.fade.jump(1.0);
        }
        if self.visible {
            self.place();
            return self.draw();
        }
        let (work, scale, _) = screen();
        if scale != self.scale {
            // Other sizes need other icons.
            self.icons.clear();
        }
        (self.work, self.scale) = (work, scale);
        self.place();
        self.draw();
        self.visible = true;
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
        // Takes no room, but the taskbar then tells when an app fills the screen.
        self.tell_taskbar(ABM_NEW);
    }

    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.tell_taskbar(ABM_REMOVE);
        // SAFETY: our own window.
        unsafe {
            let _ = KillTimer(Some(self.window), TIDY);
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        self.visible = false;
        self.covered = false;
        self.fade.jump(0.0);
        self.hover = Spot::Nothing;
        // Nothing is kept for a card nobody sees.
        self.face = None;
        self.icons.clear();
    }

    fn tell_taskbar(&self, what: u32) {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.window,
            uCallbackMessage: TASKBAR,
            ..Default::default()
        };
        // SAFETY: `data` is valid for the call.
        unsafe { SHAppBarMessage(what, &mut data) };
    }

    /// The card stands on the lower right corner and grows upwards.
    fn place(&self) {
        style(self.window, self.theme.dark);
        let (width, height) = ((WIDTH * self.scale).round() as i32, (self.plan().height() * self.scale).round() as i32);
        let gap = (GAP * self.scale).round() as i32;
        let (left, top) = (self.work.right - gap - width, self.work.bottom - gap - height);
        // SAFETY: our own window.
        let _ = unsafe { SetWindowPos(self.window, None, left, top, width, height, SWP_NOACTIVATE | SWP_NOZORDER) };
        self.show_fade();
    }

    fn show_fade(&self) {
        let alpha = (self.fade.value * 255.0).round() as u8;
        // SAFETY: our own window, which is layered.
        let _ = unsafe { SetLayeredWindowAttributes(self.window, Default::default(), alpha, LWA_ALPHA) };
    }

    fn move_on(&mut self) -> bool {
        let running = self.moving && self.jobs.iter().any(|job| matches!(job.state, State::Running));
        let bars = self.jobs.iter().any(|job| job.bar.is_moving());
        if !self.visible || self.covered || !(running || bars || self.fade.is_moving()) {
            self.last = None;
            return false;
        }
        let now = Instant::now();
        let seconds = self.last.replace(now).map_or(0.008, |last| (now - last).as_secs_f32().min(0.035));
        if self.fade.step(seconds, 0.06, 0.01) {
            self.show_fade();
            if self.fade.value == 0.0 {
                self.hide();
                return false;
            }
        }
        if running || bars {
            self.sweep = (self.sweep + seconds / 1.3).fract();
            for job in &mut self.jobs {
                job.bar.step(seconds, 0.12, 0.002);
            }
            self.draw();
        }
        true
    }

    fn draw(&mut self) {
        // While it fades out there is nothing left to draw.
        if self.plan().height() == 0.0 {
            return;
        }
        if self.face.is_none() {
            self.face = Face::new(self.window, self.scale).ok();
        }
        let Some(mut face) = self.face.take() else { return };
        face.canvas.begin(&self.theme);
        let drawn = self.draw_jobs(&face).and_then(|()| self.draw_shelf(&mut face));
        // After a lost graphics device the next picture starts from scratch.
        if face.canvas.end().and(drawn).is_ok() {
            self.face = Some(face);
        }
    }

    fn draw_jobs(&self, face: &Face) -> Result<()> {
        let (canvas, theme) = (&face.canvas, &self.theme);
        for (index, job) in self.jobs.iter().take(MOST_JOBS).enumerate() {
            let top = index as f32 * JOB;
            let right = WIDTH - PAD;
            let side = match &job.state {
                State::Running if job.total == 100 => format!("{} %", job.done),
                State::Running if job.total > 1 => fill("{} of {}", &[&job.done, &job.total]),
                State::Done(_) => tr("Done").to_owned(),
                _ => String::new(),
            };
            let side = canvas.layout(&side, &face.detail, 100.0, 32.0)?;
            let mut taken = width(&side)?;
            let color = if let State::Done(_) = job.state { theme.accent } else { theme.muted };
            canvas.text_at(&side, right - taken, top + 6.0, color);
            if let State::Done(_) = job.state {
                taken += 20.0;
                face.glyph("\u{E73E}", right - taken, top + 6.0, (16.0, 32.0), theme.accent)?;
            }
            let title = canvas.layout(&job.title, &face.title, right - taken - 12.0 - PAD, 32.0)?;
            canvas.text_at(&title, PAD, top + 6.0, theme.text);
            if let State::Failed(_, message) = &job.state {
                let message = canvas.layout(message, &face.message, WIDTH - 2.0 * PAD, 30.0)?;
                canvas.text_at(&message, PAD, top + 32.0, theme.accent);
                continue;
            }
            if let State::Offer(..) = &job.state {
                let over = self.hover == Spot::Job(index);
                let middle = WIDTH / 2.0;
                for (strong, left, right, chosen) in
                    [(true, PAD, middle - 4.0, !self.right), (false, middle + 4.0, right, self.right)]
                {
                    let text = if strong { tr("Update now") } else { tr("Later") };
                    let back = match (strong, over && chosen) {
                        (true, true) => theme.accent,
                        (true, false) | (false, true) => theme.selection,
                        (false, false) => theme.line,
                    };
                    canvas.fill(left, top + 34.0, right, top + JOB - 2.0, 6.0, back);
                    let text = canvas.layout(text, &face.detail, right - left, JOB - 36.0)?;
                    let color = if strong && over && chosen { theme.on_accent } else { theme.text };
                    canvas.text_at(&text, left + (right - left - width(&text)?) / 2.0, top + 34.0, color);
                }
                continue;
            }
            let (from, to) = (top + 42.0, top + 46.0);
            canvas.fill(PAD, from, right, to, 2.0, theme.line);
            let length = right - PAD;
            if job.bar.value > 0.0 {
                canvas.fill(PAD, from, PAD + length * job.bar.value, to, 2.0, theme.accent);
            }
            if let State::Running = job.state {
                // A light runs along, because one large file may take a while.
                let place = if self.moving { self.sweep * 1.35 - 0.35 } else { 0.0 };
                let (start, end) = (PAD + length * place, PAD + length * (place + 0.35));
                canvas.fade(if job.total > 1 { 0.45 } else { 1.0 });
                canvas.fill(start.max(PAD), from, end.min(right), to, 2.0, theme.accent);
                canvas.fade(1.0);
            }
        }
        Ok(())
    }

    fn draw_shelf(&self, face: &mut Face) -> Result<()> {
        let (plan, theme) = (self.plan(), &self.theme);
        if !plan.shelf {
            return Ok(());
        }
        let top = plan.shelf_top();
        if plan.jobs > 0 {
            face.canvas.fill(0.0, top, WIDTH, top + 1.0, 0.0, theme.line);
        }
        let head = face.canvas.layout(tr("Shelf"), &face.title, 120.0, HEAD)?;
        face.canvas.text_at(&head, PAD, top, theme.text);
        if plan.items > 0 {
            let count = face.canvas.layout(&plan.items.to_string(), &face.detail, 60.0, HEAD)?;
            face.canvas.text_at(&count, PAD + width(&head)? + 8.0, top, theme.muted);
        }
        let button = WIDTH - 8.0 - BUTTON;
        let color = if self.hover == Spot::Close { theme.accent } else { theme.muted };
        face.glyph("\u{E711}", button, top, (BUTTON, HEAD), color)?;

        let top = top + HEAD;
        if plan.items == 0 {
            let area = D2D_RECT_F { left: PAD, top, right: WIDTH - PAD, bottom: top + EMPTY - 6.0 };
            face.canvas.outline(area, 8.0, 1.0, theme.line);
            let text = face.canvas.layout(tr("Drop files here"), &face.title, 200.0, EMPTY - 6.0)?;
            face.canvas.text_at(&text, (WIDTH - width(&text)?) / 2.0, top, theme.muted);
        }
        let first = self.first_shown();
        for (row, item) in self.shelf[first..].iter().enumerate() {
            let top = top + row as f32 * ITEM;
            let over = self.hover == Spot::Item(row) || self.hover == Spot::Remove(row);
            if over {
                face.canvas.fill(8.0, top + 1.0, WIDTH - 8.0, top + ITEM - 1.0, 6.0, theme.selection);
                let color = if self.hover == Spot::Remove(row) { theme.accent } else { theme.muted };
                face.glyph("\u{E711}", button, top, (BUTTON, ITEM), color)?;
            }
            let key = icon_key(&item.path, item.folder);
            if let Some(pixels) = self.icons.get(&key) {
                if !face.bitmaps.contains_key(&key) {
                    face.bitmaps.insert(key.clone(), face.canvas.upload(pixels)?);
                }
                let icon = top + (ITEM - ICON) / 2.0;
                let area = D2D_RECT_F { left: PAD, top: icon, right: PAD + ICON, bottom: icon + ICON };
                let mode = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
                // SAFETY: between `begin` and `end` of the canvas the bitmap belongs to.
                unsafe { face.canvas.context.DrawBitmap(&face.bitmaps[&key], Some(&area), 1.0, mode, None, None) };
            }
            let left = PAD + ICON + 10.0;
            let name = face.canvas.layout(split(&item.path).1, &face.title, button - left, ITEM)?;
            face.canvas.text_at(&name, left, top, theme.text);
        }
        if plan.items > 1 {
            let top = top + plan.shown() as f32 * ITEM + 4.0;
            let over = self.hover == Spot::All;
            face.canvas.fill(
                8.0,
                top,
                WIDTH - 8.0,
                top + ALL - 6.0,
                6.0,
                if over { theme.selection } else { theme.line },
            );
            let text = face.canvas.layout(&fill("Drag all {}", &[&plan.items]), &face.title, 200.0, ALL - 6.0)?;
            let color = if over { theme.accent } else { theme.text };
            face.canvas.text_at(&text, (WIDTH - width(&text)?) / 2.0, top, color);
        }
        if self.offered {
            let area =
                D2D_RECT_F { left: 3.0, top: plan.shelf_top() + 3.0, right: WIDTH - 3.0, bottom: plan.height() - 3.0 };
            // SAFETY: between `begin` and `end`.
            unsafe { face.canvas.context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
            face.canvas.outline(area, 7.0, 2.0, theme.accent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> Item {
        Item { path: path.into(), folder: false }
    }

    #[test]
    fn nothing_to_show_means_no_card() {
        assert_eq!(Plan::default().height(), 0.0);
        assert!(Plan { shelf: true, ..Plan::default() }.height() > HEAD);
    }

    #[test]
    fn every_part_is_where_it_is_drawn() {
        let plan = Plan { jobs: 1, shelf: true, items: 9 };
        let middle = WIDTH / 2.0;
        let rows = JOB + HEAD;
        for (x, y, spot) in [
            (middle, 5.0, Spot::Job(0)),
            (middle, JOB + 5.0, Spot::All),
            (WIDTH - 20.0, JOB + 5.0, Spot::Close),
            (middle, rows + 5.0, Spot::Item(0)),
            (WIDTH - 20.0, rows + ITEM + 5.0, Spot::Remove(1)),
            (middle, rows + 6.0 * ITEM + 10.0, Spot::All),
            (middle, plan.height() + 1.0, Spot::Nothing),
            (-1.0, 5.0, Spot::Nothing),
        ] {
            assert_eq!(plan.spot(x, y), spot, "{x} {y}");
        }
        let empty = Plan { items: 0, ..plan };
        assert_eq!(empty.spot(middle, rows + 5.0), Spot::Nothing);
    }

    #[test]
    fn the_shelf_has_every_file_once() {
        let mut shelf = vec![item(r"C:\Ä.txt")];
        add(&mut shelf, vec![item(r"c:\ä.TXT"), item(r"C:\b.txt"), item(r"C:\b.txt")]);
        assert_eq!(shelf, [item(r"C:\Ä.txt"), item(r"C:\b.txt")]);
    }

    #[test]
    fn files_from_two_folders_travel_together() {
        let folder = std::env::temp_dir().join(format!("flitbar-shelf-{}", std::process::id()));
        let inner = folder.join("größe");
        std::fs::create_dir_all(&inner).unwrap();
        let paths = [folder.join("a.txt"), inner.join("b.txt")];
        paths.iter().for_each(|path| std::fs::write(path, "x").unwrap());
        let mut names: Vec<String> = paths.iter().map(|path| path.to_str().unwrap().to_owned()).collect();
        names.push(folder.to_str().unwrap().to_owned());
        // SAFETY: balanced on this thread, `data` is gone before.
        let mut found = unsafe {
            OleInitialize(None).unwrap();
            let found = files(&data(&names).unwrap());
            OleUninitialize();
            found
        };
        std::fs::remove_dir_all(&folder).unwrap();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        names.sort();
        // The folder for temporary files may have a short name like `RUNNER~1`, which comes back long.
        let end = |path: &str| path[path.find("flitbar-shelf-").unwrap()..].to_owned();
        let found_names: Vec<_> = found.iter().map(|item| end(&item.path)).collect();
        assert_eq!(found_names, names.iter().map(|name| end(name)).collect::<Vec<_>>());
        assert_eq!(found.iter().filter(|item| item.folder).count(), 1);
    }
}
