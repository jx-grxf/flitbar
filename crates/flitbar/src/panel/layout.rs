//! What is on each page and where. No Windows calls, so it can be tested.

use flitbar_core::features::{ALL, Feature};
use flitbar_core::filter::{self, Filter};
use flitbar_core::language::{self, Language, fill, tr};
use flitbar_core::settings::{Look, Settings, Start};
use flitbar_core::updates::{Channel, Status, Version, highlights};

use super::demo::demo;
use crate::files::State;

pub const WIDTH: f32 = 780.0;
pub const HEIGHT: f32 = 580.0;
/// Left of this are the names of the pages.
pub const SIDE: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Hello,
    ChooseLook,
    ChooseFiles,
    Ready,
    General,
    Features,
    Look,
    Files,
    Taskbar,
    About,
    /// What a newer Flitbar brings, without the other pages next to it.
    Update,
}

const STEPS: [Page; 4] = [Page::Hello, Page::ChooseLook, Page::ChooseFiles, Page::Ready];

impl Page {
    /// The position in the welcome, `None` for the settings.
    pub fn step(self) -> Option<usize> {
        STEPS.iter().position(|&page| page == self)
    }

    /// Whether it fills the window, without the names of the other pages.
    pub fn is_alone(self) -> bool {
        self == Page::Update || self.step().is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Go(Page),
    Finish,
    Hotkey,
    Look(Look),
    Start(Start),
    Autostart(bool),
    ContextMenu(bool),
    Tray(bool),
    Language(Language),
    HideSearch(bool),
    SearchKeys(bool),
    RestartTaskbar,
    /// Search files, reading them right away or quietly in the background.
    Index {
        quietly: bool,
    },
    NoFiles,
    Rebuild,
    Drive(String, bool),
    AddFolder,
    Include(String),
    DefaultExclusions,
    OpenFile,
    OpenProject,
    ReportBug,
    WhatsNew,
    LookForUpdate,
    /// Opens the page about the newer version.
    Update,
    Install,
    Later,
    Channel(Channel),
    Daily(bool),
    /// Plays a feature in the showcase.
    Show(Feature),
    Feature(Feature, bool),
    ShowFilter(Filter, bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Item {
    /// Stays the same while the item changes, so it can move from one state to the other.
    pub fn name(&self) -> Option<&str> {
        match &self.part {
            Part::Switch { text, .. } | Part::Toggle { text, .. } => Some(text),
            _ => None,
        }
    }

    /// What frames the pages and stays when they change.
    pub fn stays(&self) -> bool {
        match self.part {
            Part::Tab { .. } | Part::Dots { .. } => true,
            Part::Button { .. } => !self.scrolls,
            _ => false,
        }
    }
}

impl Area {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..self.left + self.width).contains(&x) && (self.top..self.top + self.height).contains(&y)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Logo,
    /// The logo with a glow, which breathes while something happens.
    Hero {
        busy: bool,
    },
    /// One thing that is new.
    Note {
        text: String,
        detail: String,
    },
    /// How many percent of the new version are here.
    Progress {
        percent: usize,
    },
    Title {
        text: String,
        centered: bool,
    },
    Heading(String),
    Text {
        text: String,
        centered: bool,
    },
    Problem(String),
    /// The keys of the hotkey, one box each.
    Keys(Vec<String>),
    Button {
        text: String,
        main: bool,
    },
    Tab {
        icon: char,
        text: String,
        selected: bool,
    },
    Switch {
        text: String,
        detail: String,
        on: bool,
    },
    Choice {
        icon: char,
        text: String,
        detail: String,
        selected: bool,
    },
    LookCard {
        look: Look,
        selected: bool,
    },
    /// A small Flitbar that shows a feature.
    Stage(Feature),
    /// A feature, with its switch next to it.
    Feature {
        icon: char,
        text: String,
        detail: String,
        selected: bool,
        on: bool,
    },
    /// Only the switch, of the feature with this name.
    Toggle {
        text: String,
        on: bool,
    },
    /// An icon above its name.
    Tile {
        icon: char,
        text: String,
    },
    /// A line with a button at its right end.
    Line {
        text: String,
        detail: String,
        button: String,
    },
    Status {
        text: String,
        busy: bool,
    },
    Dots {
        step: usize,
        of: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub area: Area,
    pub part: Part,
    pub action: Option<Action>,
    /// Moves with the wheel.
    pub scrolls: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveLine {
    pub id: String,
    pub root: String,
    pub label: String,
    pub removable: bool,
    pub on: bool,
    pub state: Option<State>,
}

/// Everything a page shows.
pub struct Facts {
    pub page: Page,
    pub settings: Settings,
    pub autostart: bool,
    /// Whether the right click menu has an entry.
    pub context_menu: bool,
    /// Whether the Windows search has no button in the taskbar.
    pub search_hidden: bool,
    /// Whether Win+S opens Flitbar.
    pub search_keys: bool,
    /// Win+S is not where it belongs until the taskbar starts again.
    pub restart: bool,
    /// Waiting for the keys of a new hotkey.
    pub capturing: bool,
    pub problem: Option<String>,
    pub drives: Vec<DriveLine>,
    pub version: Version,
    pub update: Status,
    /// What the showcase plays.
    pub shown: Feature,
}

struct Builder {
    items: Vec<Item>,
    left: f32,
    width: f32,
    top: f32,
    scrolls: bool,
}

impl Builder {
    fn add(&mut self, height: f32, gap: f32, part: Part, action: Option<Action>) {
        let area = Area { left: self.left, top: self.top, width: self.width, height };
        self.items.push(Item { area, part, action, scrolls: self.scrolls });
        self.top += height + gap;
    }

    /// Several items next to each other.
    fn row(&mut self, height: f32, gap: f32, parts: Vec<(Part, Option<Action>)>) {
        const SPACE: f32 = 12.0;
        let width = (self.width - SPACE * (parts.len() as f32 - 1.0)) / parts.len() as f32;
        for (index, (part, action)) in parts.into_iter().enumerate() {
            let area = Area { left: self.left + index as f32 * (width + SPACE), top: self.top, width, height };
            self.items.push(Item { area, part, action, scrolls: self.scrolls });
        }
        self.top += height + gap;
    }

    fn at(&mut self, area: Area, part: Part, action: Action) {
        self.items.push(Item { area, part, action: Some(action), scrolls: false });
    }

    fn title(&mut self, text: &str, centered: bool) {
        self.add(38.0, 6.0, Part::Title { text: text.into(), centered }, None);
    }

    fn heading(&mut self, text: &str) {
        self.top += 10.0;
        self.add(22.0, 6.0, Part::Heading(text.into()), None);
    }

    fn text(&mut self, text: &str, lines: usize, centered: bool) {
        self.add(20.0 * lines as f32, 10.0, Part::Text { text: text.into(), centered }, None);
    }

    fn switch(&mut self, text: &str, detail: &str, on: bool, action: Action) {
        self.add(56.0, 8.0, Part::Switch { text: text.into(), detail: detail.into(), on }, Some(action));
    }

    fn hotkey(&mut self, facts: &Facts) {
        let keys = if facts.capturing {
            vec![tr("Press the new keys").to_owned()]
        } else {
            facts.settings.hotkey.to_string().split('+').map(str::to_owned).collect()
        };
        self.add(58.0, 8.0, Part::Keys(keys), Some(Action::Hotkey));
        if let Some(problem) = &facts.problem {
            self.add(20.0, 8.0, Part::Problem(problem.clone()), None);
        }
    }

    fn looks(&mut self, look: Look) {
        let card = |card| (Part::LookCard { look: card, selected: card == look }, Some(Action::Look(card)));
        self.row(138.0, 12.0, [Look::Glass, Look::Neutral, Look::Compact].map(card).into());
    }

    fn start(&mut self, start: Start) {
        let on = start == Start::Recent;
        let other = if on { Start::Bar } else { Start::Recent };
        self.switch(tr("Show what you use most"), tr("Below the empty search bar"), on, Action::Start(other));
    }

    /// Which kinds are below the bar.
    fn filters(&mut self, facts: &Facts) {
        let on = facts.settings.features.has(Feature::Filters);
        let detail = tr("Choose which ones. Tab goes through them");
        self.switch(tr("Kinds below the bar"), detail, on, Action::Feature(Feature::Filters, !on));
        if !on {
            return;
        }
        for pair in filter::ALL.chunks(2) {
            let switch = |&filter: &Filter| {
                let on = !facts.settings.hidden_filters.contains(&filter);
                let part = Part::Switch { text: filter.name().into(), detail: String::new(), on };
                (part, Some(Action::ShowFilter(filter, !on)))
            };
            self.row(44.0, 8.0, pair.iter().map(switch).collect());
        }
    }

    fn drives(&mut self, facts: &Facts) {
        for drive in &facts.drives {
            let letter = drive.root.trim_end_matches('\\');
            let name = match drive.label.as_str() {
                "" if drive.removable => fill("USB drive ({})", &[&letter]),
                "" => fill("Local disk ({})", &[&letter]),
                label => format!("{label} ({letter})"),
            };
            let detail = match drive.state.filter(|_| drive.on) {
                Some(state) => describe(state),
                None if drive.on => tr("Starts in a moment").into(),
                None if drive.removable => tr("Can be unplugged, off unless you want it").into(),
                None => tr("Not searched").into(),
            };
            self.switch(&name, &detail, drive.on, Action::Drive(drive.id.clone(), !drive.on));
        }
    }
}

fn describe(state: State) -> String {
    match state {
        State::Waiting => tr("Waiting for its turn").into(),
        State::Scanning(found) => fill("Indexing, {} so far", &[&thousands(found)]),
        State::Ready(count) => fill("{} files and folders", &[&thousands(count)]),
        State::Unreadable => tr("Cannot be read").into(),
    }
}

fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(if language::current() == Language::German { '.' } else { ',' });
        }
        text.push(digit);
    }
    text
}

/// One line about all drives together.
fn status(facts: &Facts) -> Part {
    if !facts.settings.files.enabled {
        return Part::Status { text: tr("File search is off").into(), busy: false };
    }
    let states: Vec<State> = facts.drives.iter().filter(|drive| drive.on).filter_map(|drive| drive.state).collect();
    let count = states.iter().map(|state| match state {
        State::Scanning(count) | State::Ready(count) => *count,
        _ => 0,
    });
    let count = thousands(count.sum());
    let busy = states.is_empty() || states.iter().any(|state| matches!(state, State::Scanning(_) | State::Waiting));
    let text =
        if busy { fill("Indexing, {} so far", &[&count]) } else { fill("Up to date, {} files and folders", &[&count]) };
    Part::Status { text, busy }
}

pub fn items(facts: &Facts) -> Vec<Item> {
    if facts.page == Page::Update {
        return update(facts);
    }
    match facts.page.step() {
        Some(step) => welcome(facts, step),
        None => settings(facts),
    }
}

fn welcome(facts: &Facts, step: usize) -> Vec<Item> {
    const MARGIN: f32 = 110.0;
    let mut page = Builder { items: Vec::new(), left: MARGIN, width: WIDTH - 2.0 * MARGIN, top: 56.0, scrolls: false };
    let mut next = tr("Next");
    match facts.page {
        Page::Hello => {
            page.add(104.0, 18.0, Part::Logo, None);
            page.title(tr("Welcome to Flitbar"), true);
            page.text(tr("Apps, files and projects, a few letters away."), 1, true);
            page.top += 14.0;
            page.text(tr("Press these keys anywhere to open it. Click them to choose others."), 1, true);
            page.hotkey(facts);
        }
        Page::ChooseLook => {
            page.title(tr("Choose your look"), true);
            page.text(tr("You can change it at any time in the settings."), 1, true);
            page.top += 14.0;
            page.looks(facts.settings.look);
            page.start(facts.settings.start);
        }
        Page::ChooseFiles => {
            page.title(tr("Find your files too?"), true);
            page.text(
                tr("Flitbar remembers the names of your files, not what is in them.\nEverything stays on this PC."),
                2,
                true,
            );
            page.top += 6.0;
            if facts.settings.files.enabled {
                page.add(44.0, 12.0, status(facts), None);
                page.scrolls = true;
                page.drives(facts);
                page.scrolls = false;
            } else {
                let choice = |icon, text: &str, detail: &str| Part::Choice {
                    icon,
                    text: text.into(),
                    detail: detail.into(),
                    selected: false,
                };
                let now = choice('\u{E945}', tr("Index now"), tr("Uses the full speed of your PC for a moment"));
                page.add(68.0, 10.0, now, Some(Action::Index { quietly: false }));
                let quietly =
                    choice('\u{E708}', tr("Index in the background"), tr("Takes longer, you will not notice it"));
                page.add(68.0, 10.0, quietly, Some(Action::Index { quietly: true }));
                let later = choice('\u{E823}', tr("Not now"), tr("You can switch it on later in the settings"));
                page.add(68.0, 10.0, later, Some(Action::Go(Page::Ready)));
                next = tr("Skip");
            }
        }
        _ => {
            page.top -= 20.0;
            page.add(STAGE, 16.0, Part::Stage(facts.shown), None);
            page.title(tr("You are ready"), true);
            let text = fill("Press {} and type the first letters of what you want.", &[&facts.settings.hotkey]);
            page.text(&text, 1, true);
            page.add(44.0, 12.0, status(facts), None);
            let detail = tr("So it is there when you need it");
            page.switch(tr("Start with Windows"), detail, facts.autostart, Action::Autostart(!facts.autostart));
            page.text(tr("Type \u{201C}settings\u{201D} in Flitbar to come back here."), 1, true);
            next = tr("Open Flitbar");
        }
    }
    let mut items = page;
    let foot = HEIGHT - 64.0;
    let button = |left, width| Area { left, top: foot, width, height: 38.0 };
    let dots = Area { left: WIDTH / 2.0 - 60.0, top: foot, width: 120.0, height: 38.0 };
    let part = Part::Dots { step, of: STEPS.len() };
    items.items.push(Item { area: dots, part, action: None, scrolls: false });
    if step > 0 {
        items.at(
            button(32.0, 100.0),
            Part::Button { text: tr("Back").into(), main: false },
            Action::Go(STEPS[step - 1]),
        );
    }
    let action = STEPS.get(step + 1).map_or(Action::Finish, |&page| Action::Go(page));
    items.at(button(WIDTH - 172.0, 140.0), Part::Button { text: next.into(), main: true }, action);
    items.items
}

fn settings(facts: &Facts) -> Vec<Item> {
    let mut tabs = Builder { items: Vec::new(), left: 14.0, width: SIDE - 28.0, top: 22.0, scrolls: false };
    for (page, icon, text) in [
        (Page::General, '\u{E713}', tr("General")),
        (Page::Features, '\u{E945}', tr("Features")),
        (Page::Look, '\u{E790}', tr("Look")),
        (Page::Files, '\u{E8B7}', tr("Files")),
        (Page::Taskbar, '\u{E90E}', tr("Taskbar")),
        (Page::About, '\u{E946}', tr("About")),
    ] {
        let part = Part::Tab { icon, text: text.into(), selected: page == facts.page };
        tabs.add(40.0, 4.0, part, Some(Action::Go(page)));
    }
    let left = SIDE + 28.0;
    let mut page = Builder { items: tabs.items, left, width: WIDTH - left - 32.0, top: 22.0, scrolls: true };
    match facts.page {
        Page::Look => {
            page.title(tr("Look"), false);
            page.looks(facts.settings.look);
            page.text(tr("Light or dark follows the Windows setting."), 1, false);
            page.start(facts.settings.start);
            page.filters(facts);
        }
        Page::Features => features(&mut page, facts),
        Page::Files => files(&mut page, facts),
        Page::Taskbar => taskbar(&mut page, facts),
        Page::About => about(&mut page, facts),
        _ => {
            page.title(tr("General"), false);
            page.heading(tr("Hotkey"));
            page.hotkey(facts);
            page.heading(tr("Start"));
            let detail = tr("So it is there when you need it");
            page.switch(tr("Start with Windows"), detail, facts.autostart, Action::Autostart(!facts.autostart));
            let detail = tr("Next to the clock. Windows may hide it behind the arrow");
            page.switch(tr("Show an icon"), detail, facts.settings.tray, Action::Tray(!facts.settings.tray));
            let detail = tr(
                "\u{201C}With Flitbar\u{201D} for files and folders. May be below \u{201C}Show more options\u{201D}",
            );
            let on = facts.context_menu;
            page.switch(tr("Show in the right click menu"), detail, on, Action::ContextMenu(!on));
            page.heading(tr("Language"));
            let own = language::current();
            // Each in its own language, for whoever ended up in the wrong one.
            let choice = |icon, text: &str, language| {
                let part = Part::Choice { icon, text: text.into(), detail: String::new(), selected: own == language };
                (part, Some(Action::Language(language)))
            };
            let languages =
                vec![choice('\u{E774}', "Deutsch", Language::German), choice('\u{E774}', "English", Language::English)];
            page.row(48.0, 8.0, languages);
            page.heading(tr("For developers"));
            let editor =
                facts.settings.editor.as_deref().unwrap_or(tr("Projects open in VS Code. Set another editor here"));
            let part =
                Part::Line { text: tr("Settings file").into(), detail: editor.into(), button: tr("Edit").into() };
            page.add(56.0, 8.0, part, Some(Action::OpenFile));
        }
    }
    page.items
}

/// The new version: what it brings, then how far it is.
fn update(facts: &Facts) -> Vec<Item> {
    const MARGIN: f32 = 100.0;
    let mut page = Builder { items: Vec::new(), left: MARGIN, width: WIDTH - 2.0 * MARGIN, top: 34.0, scrolls: false };
    let busy = matches!(facts.update, Status::Loading(..) | Status::Checking);
    page.add(104.0, 14.0, Part::Hero { busy }, None);
    let own = || fill("You have {}", &[&facts.version]);
    let (title, detail, notes) = match &facts.update {
        Status::Ready(release) => {
            let size = fill("{} MB", &[&(release.size >> 20).max(1)]);
            (
                fill("Flitbar {} is here", &[&release.version]),
                format!("{}  \u{00B7}  {size}", own()),
                &release.notes[..],
            )
        }
        Status::Loading(release, percent) => {
            let detail =
                if *percent < 100 { tr("Getting the new version") } else { tr("Flitbar restarts in a moment") };
            (fill("Flitbar {}", &[&release.version]), detail.to_owned(), &release.notes[..])
        }
        Status::Failed(message) => (tr("That did not work").to_owned(), message.clone(), ""),
        Status::Checking => (tr("Looking for updates").to_owned(), own(), ""),
        _ => (tr("You have the newest version").to_owned(), format!("Flitbar {}", facts.version), ""),
    };
    page.title(&title, true);
    page.text(&detail, 1, true);
    page.top += 6.0;
    page.scrolls = true;
    for (text, detail) in highlights(notes, language::current()) {
        page.add(52.0, 6.0, Part::Note { text, detail }, None);
    }
    let foot = HEIGHT - 64.0;
    let button = |page: &mut Builder, left, width, text: &str, main, action| {
        let area = Area { left, top: foot, width, height: 40.0 };
        page.at(area, Part::Button { text: text.into(), main }, action);
    };
    let middle = WIDTH / 2.0;
    match &facts.update {
        Status::Loading(_, percent) => {
            let area = Area { left: MARGIN, top: foot, width: WIDTH - 2.0 * MARGIN, height: 40.0 };
            page.items.push(Item { area, part: Part::Progress { percent: *percent }, action: None, scrolls: false });
        }
        Status::Ready(_) => {
            button(&mut page, middle - 206.0, 150.0, tr("Later"), false, Action::Later);
            button(&mut page, middle - 44.0, 250.0, tr("Update now"), true, Action::Install);
        }
        Status::Failed(_) => {
            button(&mut page, middle - 206.0, 150.0, tr("Close"), false, Action::Later);
            button(&mut page, middle - 44.0, 250.0, tr("Try again"), true, Action::LookForUpdate);
        }
        _ => button(&mut page, middle - 100.0, 200.0, tr("Close"), true, Action::Later),
    }
    page.items
}

fn taskbar(page: &mut Builder, facts: &Facts) {
    page.title(tr("Taskbar"), false);
    page.heading(tr("Windows search"));
    let detail = tr("Makes room for Flitbar. Off brings it back");
    page.switch(tr("Hide its button"), detail, facts.search_hidden, Action::HideSearch(!facts.search_hidden));
    let detail = tr("Win+Shift+S for screenshots then needs a running Flitbar too");
    page.switch(tr("Win+S opens Flitbar"), detail, facts.search_keys, Action::SearchKeys(!facts.search_keys));
    if facts.restart {
        let part = Part::Line {
            text: tr("Win+S changes when the taskbar restarts").into(),
            detail: tr("It is gone for a moment and folder windows may close. Or sign out later").into(),
            button: tr("Restart").into(),
        };
        page.add(56.0, 8.0, part, Some(Action::RestartTaskbar));
    }
    if let Some(problem) = &facts.problem {
        page.add(20.0, 8.0, Part::Problem(problem.clone()), None);
    }
    page.heading(tr("Flitbar in the taskbar"));
    page.text(
        tr("Right click the Flitbar icon in the taskbar now and choose \u{201C}Pin to taskbar\u{201D}.\nWindows leaves \
         that to you. From then on one click opens the search."),
        2,
        false,
    );
}

/// Room for the bar and three rows.
const STAGE: f32 = 172.0;

fn features(page: &mut Builder, facts: &Facts) {
    page.scrolls = false;
    page.add(STAGE, 12.0, Part::Stage(facts.shown), None);
    page.scrolls = true;
    for feature in ALL {
        let demo = demo(feature);
        let on = facts.settings.features.has(feature);
        let (left, top, width, height) = (page.left, page.top, page.width, 56.0);
        // The row plays the scene, its right end is the switch.
        let end = 72.0;
        let part = Part::Feature {
            icon: demo.icon,
            text: tr(demo.name).into(),
            detail: tr(demo.detail).into(),
            selected: feature == facts.shown,
            on,
        };
        let area = Area { left, top, width: width - end, height };
        page.items.push(Item { area, part, action: Some(Action::Show(feature)), scrolls: true });
        let area = Area { left: left + width - end, top, width: end, height };
        let part = Part::Toggle { text: tr(demo.name).into(), on };
        page.items.push(Item { area, part, action: Some(Action::Feature(feature, !on)), scrolls: true });
        page.top += height + 6.0;
    }
}

fn about(page: &mut Builder, facts: &Facts) {
    let channel = facts.settings.updates.channel.unwrap_or(facts.version.channel());
    page.add(88.0, 6.0, Part::Logo, None);
    page.title("Flitbar", true);
    let kind = if facts.version.is_beta() { tr("Beta") } else { tr("Stable") };
    page.text(&format!("Version {}  \u{00B7}  {kind}", facts.version), 1, true);
    page.top += 4.0;

    let line =
        |text: String, detail: &str, button: &str| Part::Line { text, detail: detail.into(), button: button.into() };
    let busy = |text: &str| Part::Status { text: text.into(), busy: true };
    let (part, action) = match &facts.update {
        Status::Unknown => (
            line(tr("Updates").into(), tr("See if there is a newer version"), tr("Check for updates")),
            Some(Action::LookForUpdate),
        ),
        Status::Checking => (busy(tr("Looking for updates")), None),
        Status::Newest => {
            let detail = if channel == Channel::Beta { tr("Beta channel") } else { tr("Stable channel") };
            (line(tr("You have the newest version").into(), detail, tr("Check again")), Some(Action::LookForUpdate))
        }
        Status::Ready(release) => {
            let detail = fill("{} MB. Flitbar restarts by itself", &[&(release.size >> 20).max(1)]);
            (line(fill("Flitbar {} is here", &[&release.version]), &detail, tr("Show")), Some(Action::Update))
        }
        Status::Loading(..) => (busy(tr("Getting the new version")), Some(Action::Update)),
        Status::Failed(message) => {
            (line(tr("That did not work").into(), message, tr("Try again")), Some(Action::LookForUpdate))
        }
    };
    page.add(56.0, 10.0, part, action);
    let choice = |icon, text: &str, detail: &str, own: Channel| {
        let part = Part::Choice { icon, text: text.into(), detail: detail.into(), selected: own == channel };
        (part, Some(Action::Channel(own)))
    };
    page.row(
        58.0,
        10.0,
        vec![
            choice('\u{E73E}', tr("Stable"), tr("Tested, for everyone"), Channel::Stable),
            choice('\u{E945}', tr("Beta"), tr("New things first"), Channel::Beta),
        ],
    );
    let daily = facts.settings.updates.daily;
    let detail = tr("Once a day. Nothing is installed without your click");
    page.switch(tr("Look for updates"), detail, daily, Action::Daily(!daily));
    page.top += 2.0;
    let tile = |icon, text: &str, action| (Part::Tile { icon, text: text.into() }, Some(action));
    page.row(
        74.0,
        10.0,
        vec![
            tile('\u{E943}', "GitHub", Action::OpenProject),
            tile('\u{EBE8}', tr("Report a bug"), Action::ReportBug),
            tile('\u{E789}', tr("What's new"), Action::WhatsNew),
            tile('\u{E76E}', tr("Welcome"), Action::Go(Page::Hello)),
        ],
    );
    page.text(tr("No tracking, no account. Open source under the MIT license."), 1, true);
}

fn files(page: &mut Builder, facts: &Facts) {
    let files = &facts.settings.files;
    page.title(tr("Files"), false);
    let action = if files.enabled { Action::NoFiles } else { Action::Index { quietly: false } };
    page.switch(tr("Search files"), tr("Names only, and they stay on this PC"), files.enabled, action);
    if !files.enabled {
        return;
    }
    page.add(44.0, 8.0, status(facts), Some(Action::Rebuild));
    page.heading(tr("Drives"));
    page.drives(facts);
    page.heading(tr("Left out"));
    page.text(tr("Folders with these names or paths are never searched."), 1, false);
    for entry in &files.exclude {
        let part = Part::Line { text: entry.clone(), detail: String::new(), button: tr("Remove").into() };
        page.add(42.0, 6.0, part, Some(Action::Include(entry.clone())));
    }
    page.top += 4.0;
    let button = |text: &str| Part::Button { text: text.into(), main: false };
    page.row(
        38.0,
        16.0,
        vec![
            (button(tr("Leave out a folder\u{2026}")), Some(Action::AddFolder)),
            (button(tr("Back to the default list")), Some(Action::DefaultExclusions)),
        ],
    );
}

#[cfg(test)]
mod tests {
    use flitbar_core::updates::Release;

    use super::*;

    fn facts(page: Page) -> Facts {
        let drive = |root: &str, removable, on, state| DriveLine {
            id: root.into(),
            root: root.into(),
            label: String::new(),
            removable,
            on,
            state,
        };
        let mut settings = Settings::default();
        settings.files.enabled = true;
        Facts {
            page,
            settings,
            autostart: false,
            context_menu: false,
            search_hidden: true,
            search_keys: true,
            restart: true,
            capturing: false,
            problem: Some("Another app uses these keys".into()),
            drives: vec![
                drive("C:\\", false, true, Some(State::Ready(445_861))),
                drive("D:\\", true, false, None),
                drive("E:\\", false, true, Some(State::Scanning(1000))),
            ],
            shown: Feature::Tools,
            version: "0.2.0-beta.1".parse().unwrap(),
            update: Status::Unknown,
        }
    }

    const PAGES: [Page; 11] = [
        Page::Update,
        Page::Features,
        Page::Hello,
        Page::ChooseLook,
        Page::ChooseFiles,
        Page::Ready,
        Page::General,
        Page::Look,
        Page::Files,
        Page::Taskbar,
        Page::About,
    ];

    #[test]
    fn nothing_overlaps_or_leaves_the_window_sideways() {
        for enabled in [true, false] {
            for page in PAGES {
                let mut facts = facts(page);
                facts.settings.files.enabled = enabled;
                let items = items(&facts);
                for (index, a) in items.iter().enumerate() {
                    assert!(a.area.left >= 0.0 && a.area.left + a.area.width <= WIDTH, "{page:?} {a:?}");
                    assert!(a.scrolls || a.area.top + a.area.height <= HEIGHT, "{page:?} {a:?}");
                    for b in items[index + 1..].iter().filter(|b| a.scrolls == b.scrolls) {
                        let apart = a.area.left + a.area.width <= b.area.left
                            || b.area.left + b.area.width <= a.area.left
                            || a.area.top + a.area.height <= b.area.top
                            || b.area.top + b.area.height <= a.area.top;
                        assert!(apart, "{page:?}: {a:?} and {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_update_page_fits_in_every_state() {
        let notes = "- **One**: a\n".repeat(12);
        let (installer, sha256) = (String::new(), String::new());
        let release = Release { version: "0.3.0".parse().unwrap(), installer, size: 3 << 20, sha256, notes };
        let states = [
            Status::Unknown,
            Status::Checking,
            Status::Newest,
            Status::Ready(release.clone()),
            Status::Loading(release, 40),
            Status::Failed("offline".into()),
        ];
        for update in states {
            let items = items(&Facts { update, ..facts(Page::Update) });
            assert!(items.iter().filter(|item| !item.scrolls).all(|item| item.area.top + item.area.height <= HEIGHT));
            let buttons = items.iter().filter(|item| matches!(item.part, Part::Button { main: true, .. })).count();
            let loads = items.iter().any(|item| matches!(item.part, Part::Progress { .. }));
            assert_eq!(buttons, usize::from(!loads));
        }
    }

    #[test]
    fn about_follows_the_version_until_a_channel_is_chosen() {
        let mut facts = facts(Page::About);
        let selected = |facts: &Facts| {
            let items = items(facts);
            let chosen = items.into_iter().find(|item| matches!(item.part, Part::Choice { selected: true, .. }));
            chosen.unwrap().action.unwrap()
        };
        assert_eq!(selected(&facts), Action::Channel(Channel::Beta));
        facts.settings.updates.channel = Some(Channel::Stable);
        assert_eq!(selected(&facts), Action::Channel(Channel::Stable));
        let height = items(&facts).iter().map(|item| item.area.top + item.area.height).fold(0.0, f32::max);
        assert!(height <= HEIGHT, "About fits without scrolling, not {height}");
    }

    #[test]
    fn the_welcome_can_be_walked_to_the_end() {
        let mut page = Page::Hello;
        for _ in 0..STEPS.len() - 1 {
            let last = items(&facts(page)).pop().unwrap();
            let Some(Action::Go(next)) = last.action else { panic!("{last:?}") };
            page = next;
        }
        assert_eq!(items(&facts(page)).pop().unwrap().action, Some(Action::Finish));
    }

    #[test]
    fn the_status_adds_up_all_drives() {
        let mut facts = facts(Page::Files);
        assert_eq!(status(&facts), Part::Status { text: "Indexing, 446,861 so far".into(), busy: true });
        facts.drives.pop();
        let text = "Up to date, 445,861 files and folders".into();
        assert_eq!(status(&facts), Part::Status { text, busy: false });
        assert_eq!([0, 999, 1000, 1_234_567].map(thousands), ["0", "999", "1,000", "1,234,567"]);
    }
}
