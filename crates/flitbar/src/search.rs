use std::collections::HashMap;

use flitbar_core::features::{Feature, Features};
use flitbar_core::history::History;
use flitbar_core::language::{fill, tr};
use flitbar_core::matching::{Query, Scorer};
use flitbar_core::projects::Project;
use flitbar_core::settings::{Look, Start};
use flitbar_core::tools::{self, Item, Tool};
use flitbar_core::{calc, color, convert};
use flitbar_index::Hit;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

use crate::blockers::Blocker;
use crate::catalog::{Entry, Kind, icon_key};
use crate::clipboard::Clips;
use crate::ports;
use crate::switcher::Open;
use crate::system::{TASKS, Task};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Look(Look),
    Start(Start),
    Autostart(bool),
    IndexAgain,
    Shelf,
    Clipboard,
    Features,
    Settings,
    Taskbar,
    Quit,
}

/// Name, other words people try, in English and German, and what it does.
const COMMANDS: [(&str, &str, Command); 14] = [
    ("Look: Glass", "Aussehen Glas", Command::Look(Look::Glass)),
    ("Look: Neutral", "Aussehen Windows", Command::Look(Look::Neutral)),
    ("Look: Compact", "Aussehen Kompakt", Command::Look(Look::Compact)),
    ("Open with just the search bar", "", Command::Start(Start::Bar)),
    ("Open with most used below the bar", "", Command::Start(Start::Recent)),
    ("Start with Windows: on", "Autostart an", Command::Autostart(true)),
    ("Start with Windows: off", "Autostart aus", Command::Autostart(false)),
    ("What Flitbar can do", "Funktionen Hilfe Features help was kann Flitbar", Command::Features),
    ("Clipboard history", "Zwischenablage Verlauf Kopiertes", Command::Clipboard),
    ("Open the shelf", "Ablage öffnen", Command::Shelf),
    ("Index files again", "Dateien neu indexieren", Command::IndexAgain),
    ("Flitbar Settings", "Einstellungen Optionen Preferences", Command::Settings),
    ("Replace Windows search", "Windows Suche ersetzen Taskleiste", Command::Taskbar),
    ("Quit Flitbar", "Beenden Exit", Command::Quit),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    App(String),
    Repository(String),
    File {
        path: String,
        folder: bool,
    },
    Copy(String),
    EndProcess {
        port: u16,
        id: u32,
    },
    Web(String),
    Run(Command),
    Tool(Tool),
    System(Task),
    /// Goes to an open window.
    Window(Open),
    /// Text from the clipboard history.
    Paste(String),
    CloseProgram(Blocker),
    /// Starts the project in a folder with this command.
    Start {
        path: String,
        command: String,
    },
    Enable(Feature),
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// The icon of what the row opens.
    Shell,
    /// A character of Segoe Fluent Icons.
    Glyph(char),
    /// A colour as `0xRRGGBB`.
    Swatch(u32),
}

/// Room kept for files when many apps match.
const FILES_AT_LEAST: usize = 3;
/// Matches scoring less than this share of the best one are left out.
const WEAKEST_PERCENT: i32 = 65;

const CALCULATOR: Icon = Icon::Glyph('\u{E8EF}');
const CODE: Icon = Icon::Glyph('\u{E943}');
const GEAR: Icon = Icon::Glyph('\u{E713}');
const NETWORK: Icon = Icon::Glyph('\u{E968}');
const GLOBE: Icon = Icon::Glyph('\u{E774}');
const CLIPBOARD: Icon = Icon::Glyph('\u{E77F}');
const LOCK: Icon = Icon::Glyph('\u{E72E}');
const PLAY: Icon = Icon::Glyph('\u{E768}');
const INFO: Icon = Icon::Glyph('\u{E946}');

#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    /// Characters of the title that matched.
    pub positions: Vec<u32>,
    pub detail: String,
    pub hint: &'static str,
    pub icon: Icon,
    pub action: Action,
}

impl Row {
    fn new(title: String, detail: impl Into<String>, hint: &'static str, icon: Icon, action: Action) -> Self {
        Self { title, positions: Vec::new(), detail: detail.into(), hint, icon, action }
    }

    pub fn note(text: impl Into<String>) -> Self {
        Self::new(text.into(), "", "", INFO, Action::Nothing)
    }

    /// What Enter does while Ctrl or Shift is held.
    pub fn hint_with(&self, ctrl: bool, shift: bool) -> &'static str {
        match self.action {
            Action::Repository(_) if ctrl => tr("Open in terminal"),
            Action::Repository(_) if shift => tr("Open folder"),
            Action::File { folder: true, .. } if ctrl => tr("Open in terminal"),
            Action::File { folder: false, .. } if ctrl => tr("Copy path"),
            Action::File { .. } if shift => tr("Show in Explorer"),
            Action::Window(_) if ctrl => tr("Put left"),
            Action::Window(_) if shift => tr("Put right"),
            Action::Paste(_) if ctrl => tr("Copy"),
            Action::App(_) if ctrl && shift => tr("Run as administrator"),
            _ => self.hint,
        }
    }

    /// The key under which a pick is remembered.
    pub fn id(&self) -> Option<&str> {
        match &self.action {
            Action::App(target) | Action::Repository(target) | Action::File { path: target, .. } => Some(target),
            _ => None,
        }
    }

    /// Under which name the icon is kept. Files of one type share theirs.
    pub fn icon_key(&self) -> Option<String> {
        match &self.action {
            Action::File { path, folder } => Some(icon_key(path, *folder)),
            Action::Window(open) => Some(open.program.clone()),
            _ => self.id().map(str::to_owned),
        }
    }
}

pub struct Search {
    pub entries: Vec<Entry>,
    pub history: History,
    /// Files found for the current text.
    pub files: Vec<Hit>,
    /// What was selected in Explorer when Flitbar opened.
    pub selection: Vec<Item>,
    pub features: Features,
    pub windows: Vec<Open>,
    pub clips: Clips,
    /// What is known about repositories, by path.
    pub projects: HashMap<String, Project>,
    /// What Enter does with a repository.
    pub repository_hint: &'static str,
    scorer: Scorer,
}

impl Search {
    pub fn new(history: History) -> Self {
        Self {
            entries: Vec::new(),
            history,
            files: Vec::new(),
            selection: Vec::new(),
            features: Features::default(),
            windows: Vec::new(),
            clips: Clips::default(),
            projects: HashMap::new(),
            repository_hint: tr("Open"),
            scorer: Scorer::default(),
        }
    }

    pub fn rows(&mut self, text: &str, start: Start, limit: usize, now: u64) -> Vec<Row> {
        let text = text.trim();
        if text.is_empty() {
            let mut rows: Vec<Row> = self.tools().map(tool_row).collect();
            if start == Start::Recent {
                rows.extend(self.favourites(now));
            }
            rows.truncate(limit);
            return rows;
        }
        if let Some(port) = text
            .strip_prefix(':')
            .filter(|port| self.features.has(Feature::Ports) && port.chars().all(|c| c.is_ascii_digit()))
        {
            return port_rows(port, limit);
        }
        let mut rows = Vec::new();
        if let Some(clips) = self.clip_rows(text, limit) {
            return clips;
        }
        if let Some(result) = calc::evaluate(text).filter(|_| self.features.has(Feature::Calculator)) {
            rows.push(Row::new(result.clone(), text, tr("Copy"), CALCULATOR, Action::Copy(result)));
        }
        if self.features.has(Feature::Convert) {
            rows.extend(converted(text, now));
        }
        if self.features.has(Feature::Projects) {
            rows.extend(self.start_rows(text));
        }
        let files = self.file_rows(text, now);
        let web = self.features.has(Feature::Web);
        let room = limit.saturating_sub(rows.len() + usize::from(web));
        rows.extend(self.matches(text, room - files.len().min(FILES_AT_LEAST).min(room), now));
        let room = limit.saturating_sub(rows.len() + usize::from(web));
        rows.extend(files.into_iter().take(room));
        if web {
            let title = fill("Search the web for \u{201C}{}\u{201D}", &[&text]);
            rows.push(Row::new(title, "", tr("Open browser"), GLOBE, Action::Web(text.to_owned())));
        } else if rows.is_empty() {
            rows.push(Row::note(tr("Nothing found")));
        }
        rows.truncate(limit);
        rows
    }

    fn matches(&mut self, text: &str, limit: usize, now: u64) -> Vec<Row> {
        let query = Query::new(text);
        // Match score, bonus, row.
        let mut found: Vec<(i32, i32, Row)> = Vec::new();
        let projects = self.features.has(Feature::Projects);
        for entry in self.entries.iter().filter(|entry| projects || entry.kind != Kind::Repository) {
            if let Some(score) = self.scorer.score(&query, &entry.name) {
                let learned = self.history.bonus(text, &entry.target, now);
                // Between equal names most people mean the app.
                let app = if entry.kind == Kind::App { 24 } else { 0 };
                found.push((score, learned + app, self.entry_row(entry)));
            }
        }
        for tool in self.tools().collect::<Vec<_>>() {
            if let Some(score) = self.scorer.score(&query, tr(tool.name())).max(self.scorer.score(&query, tool.words()))
            {
                // Whoever selects something first most likely means that.
                found.push((score, 60, tool_row(tool)));
            }
        }
        for (name, words, command) in COMMANDS {
            let name = tr(name);
            // Commands need a real hint of their name, or "s" would list half of them.
            if text.chars().count() >= 3
                && let Some(score) = self.scorer.score(&query, name).max(self.scorer.score(&query, words))
            {
                found.push((score, -40, Row::new(name.into(), "Flitbar", tr("Run"), GEAR, Action::Run(command))));
            }
        }
        for (name, words, icon, task) in TASKS {
            let (english, name) = (name, tr(name));
            if text.chars().count() >= 2
                && self.features.has(Feature::Windows)
                && let Some(score) =
                    [name, words, english].into_iter().filter_map(|known| self.scorer.score(&query, known)).max()
            {
                let (detail, hint) = if let Task::Page(_) = task {
                    (tr("Windows settings"), tr("Open"))
                } else {
                    ("Windows", tr("Run"))
                };
                found.push((score, -20, Row::new(name.into(), detail, hint, Icon::Glyph(icon), Action::System(task))));
            }
        }
        if self.features.has(Feature::Switcher) && text.chars().count() >= 2 {
            for open in &self.windows {
                let score = self.scorer.score(&query, &open.title).max(self.scorer.score(&query, open.app()));
                // The word itself lists them all.
                let score = score.max(self.scorer.score(&query, "Open windows Fenster").map(|score| score / 2));
                if let Some(score) = score {
                    found.push((score, 20, window_row(open)));
                }
            }
        }
        // Next to a good match, letters scattered over a long name are only noise.
        let best = found.iter().map(|(score, ..)| *score).max().unwrap_or(0);
        found.retain(|(score, bonus, _)| score * 100 >= best * WEAKEST_PERCENT || *bonus > 24);
        found.sort_by(|a, b| (b.0 + b.1).cmp(&(a.0 + a.1)).then_with(|| a.2.title.cmp(&b.2.title)));
        found.truncate(limit);
        let rows = found.into_iter().map(|(.., mut row)| {
            row.positions = self.scorer.positions(&query, &row.title);
            row
        });
        rows.collect()
    }

    fn tools(&self) -> impl Iterator<Item = Tool> {
        let wanted = |tool: &Tool| {
            self.features.has(match tool {
                Tool::Shelf => Feature::Shelf,
                Tool::Blockers => Feature::Blockers,
                _ => Feature::Tools,
            })
        };
        tools::fitting(&self.selection).into_iter().filter(wanted)
    }

    /// `clip` lists what was copied, `clip word` searches it.
    fn clip_rows(&self, text: &str, limit: usize) -> Option<Vec<Row>> {
        let (first, words) = text.split_once(' ').unwrap_or((text, ""));
        if !["clip", "clipboard", "zwischenablage"].contains(&first.to_lowercase().as_str()) {
            return None;
        }
        if !self.features.has(Feature::Clipboard) {
            let title = tr("Remember what you copy").to_owned();
            let detail = tr("Only until Flitbar ends, never on the disk");
            return Some(vec![Row::new(title, detail, tr("Switch on"), CLIPBOARD, Action::Enable(Feature::Clipboard))]);
        }
        let rows: Vec<Row> = self.clips.find(words).take(limit).map(|clip| clip_row(clip)).collect();
        match (rows.is_empty(), words.is_empty()) {
            (false, _) => Some(rows),
            (true, true) => Some(vec![Row::note(tr("Copy some text, and it appears here"))]),
            // It may be the name of an app.
            (true, false) => None,
        }
    }

    /// `run flitbar` starts the project of that name.
    fn start_rows(&mut self, text: &str) -> Vec<Row> {
        let Some((first, name)) = text.split_once(' ') else { return Vec::new() };
        if !["run", "start", "starte"].contains(&first.to_lowercase().as_str()) || name.trim().is_empty() {
            return Vec::new();
        }
        let query = Query::new(name);
        let mut found: Vec<(i32, Row)> = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.kind == Kind::Repository) {
            let Some(score) = self.scorer.score(&query, &entry.name) else { continue };
            // Until it is known how it starts, Enter does nothing.
            let command = match self.projects.get(&entry.target) {
                Some(Project { run: Some(command), .. }) => command.clone(),
                Some(_) => continue,
                None => String::new(),
            };
            let action = Action::Start { path: entry.target.clone(), command: command.clone() };
            found.push((score, Row::new(fill("Start {}", &[&entry.name]), command, tr("Run"), PLAY, action)));
        }
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        found.into_iter().take(3).map(|(_, row)| row).collect()
    }

    fn file_rows(&self, text: &str, now: u64) -> Vec<Row> {
        // Repositories have a row of their own.
        let known = |path: &str| self.entries.iter().any(|entry| entry.target.eq_ignore_ascii_case(path));
        let mut hits: Vec<(i32, &Hit)> = self
            .files
            .iter()
            .filter(|hit| !known(&hit.path))
            .map(|hit| (hit.score + self.history.bonus(text, &hit.path, now), hit))
            .collect();
        hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let rows = hits.into_iter().map(|(_, hit)| {
            let name = hit.path.rsplit('\\').next().unwrap_or(&hit.path);
            let action = Action::File { path: hit.path.clone(), folder: hit.folder };
            let mut row = Row::new(name.to_owned(), short_path(&hit.path), tr("Open"), Icon::Shell, action);
            row.positions = word_positions(name, text);
            row
        });
        rows.collect()
    }

    fn favourites(&self, now: u64) -> Vec<Row> {
        let ids = self.history.favourites(now);
        ids.iter()
            .filter_map(|id| self.entries.iter().find(|entry| entry.target == *id))
            .take(5)
            .map(|entry| self.entry_row(entry))
            .collect()
    }

    fn entry_row(&self, entry: &Entry) -> Row {
        let (detail, hint, action) = match entry.kind {
            Kind::App => (tr("App").to_owned(), tr("Open"), Action::App(entry.target.clone())),
            Kind::Repository => {
                let state = self.projects.get(&entry.target).map(Project::describe).filter(|state| !state.is_empty());
                (
                    state.unwrap_or_else(|| short_path(&entry.target)),
                    self.repository_hint,
                    Action::Repository(entry.target.clone()),
                )
            }
        };
        Row::new(entry.name.clone(), detail, hint, Icon::Shell, action)
    }
}

fn tool_row(tool: Tool) -> Row {
    let icon = Icon::Glyph(match tool {
        Tool::Smaller => '\u{E73F}',
        Tool::Jpeg | Tool::Png => '\u{E8B9}',
        Tool::Pdf => '\u{EA90}',
        Tool::Extract => '\u{E838}',
        Tool::Shelf => '\u{E7B8}',
        Tool::Zip => '\u{F012}',
        Tool::CopyPath => '\u{E8C8}',
        Tool::Blockers => '\u{E72E}',
    });
    let hint = match tool {
        Tool::CopyPath => tr("Copy"),
        Tool::Shelf => tr("Keep"),
        Tool::Blockers => tr("Check"),
        _ => tr("Create"),
    };
    Row::new(tr(tool.name()).into(), tr(tool.detail()), hint, icon, Action::Tool(tool))
}

fn window_row(open: &Open) -> Row {
    let app = open.app();
    let detail = if app.is_empty() { tr("Window").to_owned() } else { fill("Window of {}", &[&app]) };
    Row::new(open.title.clone(), detail, tr("Switch"), Icon::Shell, Action::Window(open.clone()))
}

fn clip_row(clip: &str) -> Row {
    let title: String = clip.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    let lines = clip.trim().lines().count();
    let detail = if lines > 1 { fill("{} lines", &[&lines]) } else { String::new() };
    Row::new(title, detail, tr("Paste"), CLIPBOARD, Action::Paste(clip.to_owned()))
}

pub fn blocker_rows(found: Vec<Blocker>, limit: usize) -> Vec<Row> {
    if found.is_empty() {
        return vec![Row::note(tr("No program uses it"))];
    }
    let rows = found.into_iter().take(limit).map(|blocker| {
        let title = blocker.name.clone();
        if blocker.closable {
            Row::new(title, tr("Uses it"), tr("Close it"), LOCK, Action::CloseProgram(blocker))
        } else {
            Row::new(title, tr("Uses it, belongs to Windows"), "", LOCK, Action::Nothing)
        }
    });
    rows.collect()
}

fn converted(text: &str, now: u64) -> Vec<Row> {
    let row = |what: &str, result: String, icon| {
        let title = result.split_whitespace().collect::<Vec<_>>().join(" ");
        Row::new(title, what, tr("Copy"), icon, Action::Copy(result))
    };
    if let Some(rgb) = color::parse(text) {
        return color::forms(rgb).map(|(what, form)| row(what, form, Icon::Swatch(rgb))).into();
    }
    match text.split_once(' ').map(|(first, rest)| (first.to_lowercase(), rest)) {
        None if ["uuid", "guid"].contains(&text.to_lowercase().as_str()) => vec![row(tr("New UUID"), uuid(), CODE)],
        None if ["ts", "unix"].contains(&text.to_lowercase().as_str()) => {
            vec![row(tr("Seconds since 1970, now"), now.to_string(), CODE)]
        }
        Some((first, rest)) if ["sha256", "hash"].contains(&first.as_str()) => {
            vec![row("SHA-256", crate::update::sha256(rest.as_bytes()), CODE)]
        }
        _ => convert::convert(text).into_iter().map(|(what, result)| row(tr(what), result, CODE)).collect(),
    }
}

/// A random one, version 4.
fn uuid() -> String {
    let mut bytes = [0u8; 16];
    // SAFETY: fills exactly the buffer.
    let _ = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    bytes[6] = bytes[6] & 0x0F | 0x40;
    bytes[8] = bytes[8] & 0x3F | 0x80;
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    [&digits[..8], &digits[8..12], &digits[12..16], &digits[16..20], &digits[20..]].join("-")
}

/// Which characters of a file name the words of the search are, sorted.
fn word_positions(name: &str, text: &str) -> Vec<u32> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let name: Vec<char> = name.chars().map(lower).collect();
    let mut positions = Vec::new();
    for word in text.replace('*', " ").split_whitespace() {
        let word: Vec<char> = word.chars().map(lower).collect();
        if let Some(at) = name.windows(word.len()).position(|part| part == word) {
            positions.extend((at..at + word.len()).map(|at| at as u32));
        }
    }
    positions.sort_unstable();
    positions.dedup();
    positions
}

/// The folder something is in, with the home folder as `~`.
fn short_path(path: &str) -> String {
    let parent = path.rsplit_once('\\').map_or(path, |(parent, _)| parent);
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    match parent.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => parent.to_owned(),
    }
}

fn port_rows(wanted: &str, limit: usize) -> Vec<Row> {
    let mut found: Vec<_> = ports::listening()
        .into_iter()
        .filter(|(port, _)| port.to_string().starts_with(wanted))
        .map(|(port, id)| (port, id, ports::process_path(id)))
        .collect();
    // The exact port first, then what the user started, then Windows itself.
    found.sort_by_key(|(port, _, path)| (port.to_string() != wanted, path.is_none(), *port));
    if found.is_empty() {
        let text =
            if wanted.is_empty() { tr("No open ports").into() } else { fill("Nothing listens on port {}", &[&wanted]) };
        return vec![Row::note(text)];
    }
    let rows = found.into_iter().take(limit).map(|(port, id, path)| {
        let name = path.as_deref().and_then(|path| path.rsplit('\\').next()).unwrap_or(tr("System process"));
        let title = format!("{port}   {name}");
        // Processes we may not even look at belong to Windows or another user.
        if path.is_some() {
            Row::new(title, format!("PID {id}"), tr("End process"), NETWORK, Action::EndProcess { port, id })
        } else {
            Row::new(title, format!("PID {id}"), "", NETWORK, Action::Nothing)
        }
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use flitbar_core::language;

    use super::*;

    fn search() -> Search {
        let mut search = Search::new(History::default());
        let entry = |kind, name: &str, target: &str| Entry { kind, name: name.into(), target: target.into() };
        search.entries = vec![
            entry(Kind::App, "Terminal", "terminal"),
            entry(Kind::App, "Microsoft Teams", "teams"),
            entry(Kind::Repository, "flitbar", r"C:\code\flitbar"),
        ];
        search
    }

    #[test]
    fn a_pick_moves_up_for_its_query() {
        let mut search = search();
        assert_eq!(search.rows("te", Start::Bar, 8, 100)[0].title, "Terminal");
        search.history.record("te", "teams", 100);
        assert_eq!(search.rows("te", Start::Bar, 8, 100)[0].title, "Microsoft Teams");
    }

    #[test]
    fn scattered_letters_disappear_next_to_a_good_match() {
        let mut search = search();
        let app = |name: &str| Entry { kind: Kind::App, name: name.into(), target: name.into() };
        search.entries = vec![app("BeamNG.drive"), app("Debuggable Package Manager")];
        let titles = |search: &mut Search| search.rows("beam", Start::Bar, 8, 100).len();
        assert_eq!(titles(&mut search), 2, "the game and the web");
        search.history.record("beam", "Debuggable Package Manager", 100);
        assert_eq!(titles(&mut search), 3);
    }

    #[test]
    fn held_keys_change_what_enter_does() {
        let rows = search().rows("flitbar", Start::Bar, 8, 100);
        let hints = [(false, false), (true, false), (false, true)].map(|(ctrl, shift)| rows[0].hint_with(ctrl, shift));
        assert_eq!(hints, ["Open", "Open in terminal", "Open folder"]);
    }

    #[test]
    fn files_come_after_apps_without_repeating_a_repository() {
        let mut search = search();
        let hit = |path: &str, score| Hit { path: path.into(), folder: false, score };
        search.files =
            vec![hit(r"C:\code\flitbar", 900), hit(r"C:\b\Flitbar 1.txt", 500), hit(r"C:\a\flitbar 2.txt", 480)];
        let titles = |search: &mut Search| -> Vec<String> {
            search
                .rows("flitbar", Start::Bar, 8, 100)
                .into_iter()
                .map(|row| row.title)
                .filter(|t| t.contains(".txt"))
                .collect()
        };
        assert_eq!(titles(&mut search), ["Flitbar 1.txt", "flitbar 2.txt"]);
        search.history.record("flitbar", r"C:\a\flitbar 2.txt", 100);
        assert_eq!(titles(&mut search), ["flitbar 2.txt", "Flitbar 1.txt"]);
        let rows = search.rows("flitbar", Start::Bar, 3, 100);
        assert!(matches!(rows[2].action, Action::Web(_)));
    }

    #[test]
    fn words_are_marked_in_file_names() {
        assert_eq!(word_positions("Über Rechnung.pdf", "über *.PDF"), [0, 1, 2, 3, 13, 14, 15, 16]);
        assert!(word_positions("a", "long word").is_empty());
    }

    #[test]
    fn a_selection_brings_its_tools() {
        let mut search = search();
        search.selection = vec![Item { path: r"C:\photo.heic".into(), folder: false }];
        let first = |search: &mut Search, text| search.rows(text, Start::Recent, 8, 100)[0].action.clone();
        assert_eq!(first(&mut search, ""), Action::Tool(Tool::Smaller));
        for (text, tool) in
            [("jpg", Tool::Jpeg), ("als pdf", Tool::Pdf), ("kleiner", Tool::Smaller), ("zip", Tool::Zip)]
        {
            assert_eq!(first(&mut search, text), Action::Tool(tool), "{text}");
        }
        assert_eq!(first(&mut search, "terminal"), Action::App("terminal".into()));
        search.selection.clear();
        assert!(search.rows("", Start::Bar, 8, 100).is_empty());
    }

    #[test]
    fn windows_settings_are_found_in_both_languages() {
        let mut search = search();
        for (text, name) in [
            ("bluetooth", "Bluetooth"),
            ("wlan", "Wi-Fi"),
            ("ton", "Sound"),
            ("bildschirm", "Display"),
            ("dunkel", "Switch dark mode"),
            ("neustart", "Restart"),
            ("herunterfahren", "Shut down"),
            ("papierkorb", "Empty Recycle Bin"),
            ("sperren", "Lock"),
        ] {
            assert_eq!(search.rows(text, Start::Bar, 8, 100)[0].title, name, "{text}");
        }
    }

    #[test]
    fn a_feature_that_is_off_shows_nothing() {
        let mut search = search();
        search.selection = vec![Item { path: r"C:\photo.heic".into(), folder: false }];
        for (feature, text) in [
            (Feature::Calculator, "2*21"),
            (Feature::Convert, "#ff8800"),
            (Feature::Windows, "bluetooth"),
            (Feature::Projects, "flitbar"),
            (Feature::Tools, "als pdf"),
            (Feature::Shelf, "in ablage legen"),
            (Feature::Blockers, "wer blockiert"),
        ] {
            let first = search.rows(text, Start::Bar, 8, 100)[0].action.clone();
            assert!(!matches!(first, Action::Web(_) | Action::Nothing), "{text}");
            search.features.set(feature, false);
            assert_ne!(search.rows(text, Start::Bar, 8, 100)[0].action, first, "{text}");
        }
        search.features.set(Feature::Web, false);
        assert!(search.rows("qqqq", Start::Bar, 8, 100)[0].icon == INFO);
    }

    #[test]
    fn copied_text_is_listed_and_searched() {
        let mut search = search();
        assert_eq!(search.rows("clip", Start::Bar, 8, 100)[0].action, Action::Enable(Feature::Clipboard));
        search.features.set(Feature::Clipboard, true);
        search.clips.add("first".into());
        search.clips.add("  two\n  lines ".into());
        let rows = search.rows("clip", Start::Bar, 8, 100);
        assert_eq!((rows[0].title.as_str(), rows[0].detail.as_str(), rows.len()), ("two lines", "2 lines", 2));
        assert_eq!(search.rows("zwischenablage FIRST", Start::Bar, 8, 100)[0].action, Action::Paste("first".into()));
        assert!(matches!(search.rows("clip studio", Start::Bar, 8, 100)[0].action, Action::Web(_)));
    }

    #[test]
    fn open_windows_are_found_by_title_and_program() {
        let mut search = search();
        let open = Open { id: 7, title: "Rechnung - Editor".into(), program: r"C:\Windows\notepad.exe".into() };
        search.windows = vec![open.clone()];
        for text in ["rechnung", "notepad", "fenster"] {
            assert_eq!(search.rows(text, Start::Bar, 8, 100)[0].action, Action::Window(open.clone()), "{text}");
        }
    }

    #[test]
    fn a_project_starts_once_its_command_is_known() {
        let mut search = search();
        let path = r"C:\code\flitbar".to_owned();
        let first = |search: &mut Search| search.rows("run flitbar", Start::Bar, 8, 100)[0].action.clone();
        assert_eq!(first(&mut search), Action::Start { path: path.clone(), command: String::new() });
        let known = Project { branch: "main".into(), changed: 2, run: Some("cargo run".into()), ..Project::default() };
        search.projects.insert(path.clone(), known);
        assert_eq!(first(&mut search), Action::Start { path: path.clone(), command: "cargo run".into() });
        assert_eq!(search.rows("flitbar", Start::Bar, 8, 100)[0].detail, "main, 2 changed");
        search.projects.insert(path, Project::default());
        assert!(matches!(first(&mut search), Action::Web(_)));
    }

    #[test]
    fn a_uuid_is_random_and_well_formed() {
        let (one, two) = (uuid(), uuid());
        assert_ne!(one, two);
        assert!(one.len() == 36 && one.as_bytes()[14] == b'4' && b"89ab".contains(&one.as_bytes()[19]), "{one}");
    }

    #[test]
    fn every_command_and_setting_is_translated() {
        let names = COMMANDS.iter().map(|(name, ..)| *name).chain(TASKS.iter().map(|(name, ..)| *name));
        let missing: Vec<_> = names.filter(|name| language::german(name).is_none()).collect();
        assert_eq!(missing, Vec::<&str>::new());
    }

    #[test]
    fn german_words_find_the_settings() {
        let rows = search().rows("einstellungen", Start::Bar, 8, 100);
        assert_eq!(rows[0].action, Action::Run(Command::Settings));
    }

    #[test]
    fn the_web_comes_last_and_the_limit_holds() {
        let rows = search().rows("t", Start::Bar, 2, 100);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].action, Action::Web("t".into()));
    }

    #[test]
    fn results_of_a_calculation_come_first() {
        assert_eq!(search().rows("2*21", Start::Bar, 8, 100)[0].action, Action::Copy("42".into()));
    }

    #[test]
    fn an_empty_query_shows_favourites_only_if_wanted() {
        let mut search = search();
        search.history.record("", "teams", 100);
        search.history.record("", "uninstalled", 100);
        assert!(search.rows(" ", Start::Bar, 8, 100).is_empty());
        assert_eq!(search.rows("", Start::Recent, 8, 100).len(), 1);
    }

    #[test]
    fn a_port_shows_its_process() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let rows = search().rows(&format!(":{port}"), Start::Bar, 8, 100);
        assert_eq!(rows[0].action, Action::EndProcess { port, id: std::process::id() });
    }
}
