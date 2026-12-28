//! Searching files. Reading, watching and searching happen on threads of their own, the window only sends orders.

pub mod drives;
mod watch;

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

use flitbar_core::settings;
use flitbar_index::{Exclusions, FileQuery, Hit, Index, Progress, Speed, refresh, scan};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};

use drives::Drive;
use watch::{Change, Watcher};

/// Changes come in groups, one update for all of them is cheaper.
const COLLECT: Duration = Duration::from_millis(700);
/// The saved index is good enough to start with. Windows has other things to do right after signing in.
const RECHECK_AFTER_START: Duration = Duration::from_secs(45);
/// Drives that can be unplugged are not watched, an open handle would block ejecting them.
const RECHECK_REMOVABLE: Duration = Duration::from_secs(600);
/// So many changed folders at once are read faster by a scan.
const MANY_FOLDERS: usize = 1500;
const HITS: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    /// Files and folders found so far.
    Scanning(usize),
    Ready(usize),
    Unreadable,
}

struct Volume {
    drive: Drive,
    index: RwLock<Index>,
    state: Mutex<State>,
    progress: Progress,
    changed: Mutex<HashSet<PathBuf>>,
}

enum Order {
    Configure(settings::Files, Speed),
    Rebuild(Speed),
    DrivesChanged,
    Shown,
    Changed,
    Lost(String),
    Scanned(Arc<Volume>, Option<Index>),
}

/// What the threads share with the window.
#[derive(Default)]
struct Shared {
    volumes: RwLock<Vec<Arc<Volume>>>,
    newest_search: AtomicUsize,
}

#[derive(Clone)]
pub struct Files {
    orders: Sender<Order>,
    searches: Sender<(usize, FileQuery)>,
    shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Files {
    /// `folder` keeps the saved indexes. `found` gets the number of the search and its results.
    pub fn start(folder: PathBuf, found: impl Fn(usize, Vec<Hit>) + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let (orders, inbox) = channel();
        let (searches, wanted) = channel::<(usize, FileQuery)>();
        let keeper = Keeper {
            orders: orders.clone(),
            shared: shared.clone(),
            folder,
            settings: settings::Files::default(),
            exclusions: Arc::default(),
            watchers: Vec::new(),
            due: Vec::new(),
            scanning: None,
            apply_at: None,
        };
        std::thread::spawn(move || keeper.run(&inbox));
        let volumes = shared.clone();
        std::thread::spawn(move || {
            while let Ok(mut search) = wanted.recv() {
                // Only the last keystroke matters.
                while let Ok(newer) = wanted.try_recv() {
                    search = newer;
                }
                let (number, query) = search;
                let volumes = volumes.volumes.read().unwrap_or_else(PoisonError::into_inner).clone();
                let mut hits: Vec<Hit> = volumes
                    .iter()
                    .flat_map(|volume| volume.index.read().unwrap_or_else(PoisonError::into_inner).search(&query, HITS))
                    .collect();
                hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
                hits.truncate(HITS);
                found(number, hits);
            }
        });
        Self { orders, searches, shared }
    }

    pub fn configure(&self, settings: &settings::Files, speed: Speed) {
        let _ = self.orders.send(Order::Configure(settings.clone(), speed));
    }

    pub fn rebuild(&self) {
        let _ = self.orders.send(Order::Rebuild(Speed::Fast));
    }

    pub fn drives_changed(&self) {
        let _ = self.orders.send(Order::DrivesChanged);
    }

    pub fn shown(&self) {
        let _ = self.orders.send(Order::Shown);
    }

    /// Starts a search and gives its number.
    pub fn search(&self, query: Option<FileQuery>) -> usize {
        let number = self.shared.newest_search.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(query) = query {
            let _ = self.searches.send((number, query));
        }
        number
    }

    pub fn states(&self) -> Vec<(String, State)> {
        let volumes = self.shared.volumes.read().unwrap_or_else(PoisonError::into_inner);
        volumes.iter().map(|volume| (volume.drive.id.clone(), volume.state())).collect()
    }
}

impl Volume {
    fn state(&self) -> State {
        match *lock(&self.state) {
            State::Scanning(_) => State::Scanning(self.progress.found.load(Ordering::Relaxed)),
            State::Ready(_) => State::Ready(self.index.read().unwrap_or_else(PoisonError::into_inner).len()),
            state => state,
        }
    }
}

/// Whether a drive is searched: what the user chose, otherwise only what is built in.
pub fn wanted(settings: &settings::Files, drive: &Drive) -> bool {
    settings.enabled && settings.drives.get(&drive.id).copied().unwrap_or(!drive.removable)
}

/// Owns the indexes and decides when to read what.
struct Keeper {
    orders: Sender<Order>,
    shared: Arc<Shared>,
    folder: PathBuf,
    settings: settings::Files,
    exclusions: Arc<Exclusions>,
    watchers: Vec<(String, Watcher)>,
    /// Scans to do, by drive id.
    due: Vec<(Instant, String, Speed)>,
    scanning: Option<Arc<Volume>>,
    apply_at: Option<Instant>,
}

impl Keeper {
    fn run(mut self, inbox: &Receiver<Order>) {
        loop {
            let scan_at = if self.scanning.is_none() { self.due.iter().map(|(at, ..)| *at).min() } else { None };
            let order = match self.apply_at.into_iter().chain(scan_at).min() {
                Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
                // Nothing to do: sleep until someone calls.
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match order {
                Ok(order) => self.obey(order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.apply_at.is_some_and(|at| at <= Instant::now()) {
                self.apply_changes();
            }
            self.scan_next();
        }
    }

    fn volumes(&self) -> Vec<Arc<Volume>> {
        self.shared.volumes.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Configure(settings, speed) => {
                let exclusions = Exclusions::new(&settings.exclude);
                // At the start there is nothing to read again, the saved index was made with the same list.
                let changed = exclusions != *self.exclusions && !self.volumes().is_empty();
                self.settings = settings;
                self.exclusions = Arc::new(exclusions);
                if changed {
                    // Watchers filter with the old exclusions.
                    self.watchers.clear();
                }
                self.update_drives(speed);
                if changed {
                    self.obey(Order::Rebuild(speed));
                }
            }
            Order::Rebuild(speed) => {
                for volume in self.volumes() {
                    self.plan(&volume.drive.id, Instant::now(), speed);
                }
            }
            Order::DrivesChanged => self.update_drives(Speed::Gentle),
            Order::Shown => {
                for volume in self.volumes().iter().filter(|volume| volume.drive.removable) {
                    let id = &volume.drive.id;
                    if !self.due.iter().any(|(_, due, _)| due == id) {
                        self.plan(id, Instant::now() + RECHECK_REMOVABLE, Speed::Gentle);
                    }
                }
            }
            Order::Changed => {
                self.apply_at.get_or_insert_with(|| Instant::now() + COLLECT);
            }
            Order::Lost(id) => self.plan(&id, Instant::now() + COLLECT, Speed::Gentle),
            Order::Scanned(volume, index) => self.scanned(&volume, index),
        }
    }

    /// Keeps only the earliest scan of a drive.
    fn plan(&mut self, id: &str, at: Instant, speed: Speed) {
        match self.due.iter_mut().find(|(_, due, _)| due == id) {
            Some(due) if due.0 <= at => {}
            Some(due) => *due = (at, id.to_owned(), speed),
            None => self.due.push((at, id.to_owned(), speed)),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.idx"))
    }

    fn update_drives(&mut self, speed: Speed) {
        let present = drives::all();
        let known = self.volumes();
        let mut volumes = Vec::new();
        for drive in present.iter() {
            if !wanted(&self.settings, drive) {
                continue;
            }
            if let Some(volume) = known.iter().find(|volume| volume.drive == *drive) {
                volumes.push(volume.clone());
                continue;
            }
            let saved = File::open(self.file(&drive.id))
                .ok()
                .and_then(|file| Index::load(&mut BufReader::new(file)).ok())
                .and_then(|mut index| index.set_root(&drive.root).then_some(index));
            let has_saved = saved.is_some();
            let index = saved.unwrap_or_else(|| Index::new(&drive.root));
            let state = if has_saved { State::Ready(index.len()) } else { State::Waiting };
            let soon = has_saved && !drive.removable && speed == Speed::Gentle;
            let at = Instant::now() + if soon { RECHECK_AFTER_START } else { Duration::ZERO };
            self.plan(&drive.id, at, speed);
            volumes.push(Arc::new(Volume {
                drive: drive.clone(),
                index: RwLock::new(index),
                state: Mutex::new(state),
                progress: Progress::default(),
                changed: Mutex::default(),
            }));
        }
        let kept = |id: &str| volumes.iter().any(|volume| volume.drive.id == id);
        self.due.retain(|(_, id, _)| kept(id));
        self.watchers.retain(|(id, _)| {
            volumes.iter().any(|volume| volume.drive.id == *id && known.iter().any(|old| Arc::ptr_eq(old, volume)))
        });
        if let Some(scanning) = &self.scanning
            && !volumes.iter().any(|volume| Arc::ptr_eq(volume, scanning))
        {
            scanning.progress.stop.store(true, Ordering::Relaxed);
        }
        // What is switched off is forgotten. An unplugged drive keeps its index for the next time.
        for drive in present.iter().filter(|drive| !kept(&drive.id)) {
            let _ = std::fs::remove_file(self.file(&drive.id));
        }
        if !self.settings.enabled {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
        for volume in &volumes {
            self.watch(volume);
        }
        *self.shared.volumes.write().unwrap_or_else(PoisonError::into_inner) = volumes;
    }

    fn watch(&mut self, volume: &Arc<Volume>) {
        let id = volume.drive.id.clone();
        if volume.drive.removable || self.watchers.iter().any(|(watched, _)| *watched == id) {
            return;
        }
        let (orders, exclusions, target) = (self.orders.clone(), self.exclusions.clone(), Arc::downgrade(volume));
        let root = PathBuf::from(&volume.drive.root);
        let watcher = Watcher::new(&volume.drive.root, move |change| {
            let Some(volume) = target.upgrade() else { return };
            match change {
                Change::Folders(mut folders) => {
                    folders.retain(|folder| !exclusions.cover(&root, folder));
                    if !folders.is_empty() {
                        lock(&volume.changed).extend(folders);
                        let _ = orders.send(Order::Changed);
                    }
                }
                Change::Lost => {
                    let _ = orders.send(Order::Lost(volume.drive.id.clone()));
                }
            }
        });
        // Drives that cannot be watched still get their scan at every start.
        if let Ok(watcher) = watcher {
            self.watchers.push((id, watcher));
        }
    }

    fn apply_changes(&mut self) {
        self.apply_at = None;
        for volume in self.volumes() {
            // A running scan would overwrite the changes. They are applied when it is done.
            if self.scanning.as_ref().is_some_and(|scanning| Arc::ptr_eq(scanning, &volume)) {
                continue;
            }
            let changed = std::mem::take(&mut *lock(&volume.changed));
            if changed.len() > MANY_FOLDERS {
                self.plan(&volume.drive.id, Instant::now(), Speed::Gentle);
            } else if !changed.is_empty() {
                refresh(&volume.index, &changed, &self.exclusions);
            }
        }
    }

    fn scan_next(&mut self) {
        if self.scanning.is_some() {
            return;
        }
        let now = Instant::now();
        let Some(at) = self.due.iter().position(|(at, ..)| *at <= now) else { return };
        let (_, id, speed) = self.due.remove(at);
        let Some(volume) = self.volumes().into_iter().find(|volume| volume.drive.id == id) else { return };
        let (orders, exclusions, job) = (self.orders.clone(), self.exclusions.clone(), volume.clone());
        volume.progress.found.store(0, Ordering::Relaxed);
        volume.progress.stop.store(false, Ordering::Relaxed);
        {
            // A drive that can already be searched stays ready while it is checked again in the background.
            let mut state = lock(&volume.state);
            if !matches!(*state, State::Ready(_)) || speed == Speed::Fast {
                *state = State::Scanning(0);
            }
        }
        self.scanning = Some(volume);
        std::thread::spawn(move || {
            if speed == Speed::Gentle {
                // SAFETY: a pseudo handle for this very thread, which ends after the scan.
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            }
            let index = scan(&job.drive.root, &exclusions, speed, &job.progress);
            let _ = orders.send(Order::Scanned(job, index));
        });
    }

    fn scanned(&mut self, volume: &Arc<Volume>, index: Option<Index>) {
        self.scanning = None;
        let stopped = volume.progress.stop.load(Ordering::Relaxed);
        if !self.volumes().iter().any(|known| Arc::ptr_eq(known, volume)) {
            return;
        }
        match index {
            Some(index) => {
                *lock(&volume.state) = State::Ready(index.len());
                let _ = self.save(&volume.drive.id, &index);
                *volume.index.write().unwrap_or_else(PoisonError::into_inner) = index;
            }
            None if !stopped => *lock(&volume.state) = State::Unreadable,
            None => {}
        }
        if !lock(&volume.changed).is_empty() {
            self.apply_at = Some(Instant::now());
        }
    }

    /// Writes next to the file and swaps, so a crash never leaves half a file.
    fn save(&self, id: &str, index: &Index) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let temporary = self.folder.join(format!("{id}.new"));
        index.save(&mut BufWriter::new(File::create(&temporary)?))?;
        std::fs::rename(temporary, self.file(id))
    }
}
