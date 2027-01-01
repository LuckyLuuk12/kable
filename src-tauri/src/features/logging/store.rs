//! In-memory log store.
//!
//! All launcher and game logs live here, in bounded ring buffers. The frontend keeps
//! no log state: it queries only the rows it renders (`query_logs`) and refetches
//! when a throttled `logs-updated` event says a stream changed. Filtering and search
//! run here, with an incrementally maintained index per stream, so large logs stay
//! cheap for the webview.

use crate::features::logging::process::{LogEvent, LogLevel};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tauri::Emitter;

/// Default cap for the launcher stream (overridden by `logging.max_memory_logs`).
const DEFAULT_LAUNCHER_CAPACITY: usize = 5_000;
/// Cap per game instance. Minecraft (especially modded) can be very chatty.
const GAME_INSTANCE_CAPACITY: usize = 50_000;
/// Finished instances kept before the oldest are dropped. Running ones are always kept.
const MAX_FINISHED_INSTANCES: usize = 10;
/// Longest message kept per entry.
const MAX_MESSAGE_CHARS: usize = 16_384;
/// Most rows returned by one query.
const MAX_PAGE_SIZE: u32 = 1_000;
/// How often pending changes are announced to the frontend.
const NOTIFY_INTERVAL: Duration = Duration::from_millis(200);

pub const LOGS_UPDATED_EVENT: &str = "logs-updated";

//? -------------------------
//? Frontend contract
//? -------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LogLevelKind {
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevelKind {
    fn index(self) -> usize {
        match self {
            Self::Error => 0,
            Self::Warn => 1,
            Self::Info => 2,
            Self::Debug => 3,
        }
    }
}

impl From<&LogLevel> for LogLevelKind {
    fn from(level: &LogLevel) -> Self {
        match level {
            LogLevel::Error => Self::Error,
            LogLevel::Warn => Self::Warn,
            LogLevel::Info => Self::Info,
            LogLevel::Debug => Self::Debug,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LogSearchMode {
    Normal,
    Regex,
    Fuzzy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LogInstanceStatus {
    Launching,
    Running,
    Closed,
    Crashed,
    Stopped,
}

impl LogInstanceStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Launching | Self::Running)
    }

    fn from_exit_code(code: i32) -> Self {
        /// Windows: closed with Ctrl+C or its console window (`STATUS_CONTROL_C_EXIT`).
        const CONTROL_C_EXIT: i32 = 0xC000_013A_u32 as i32;

        match code {
            0 => Self::Closed,
            // Unix: ended by SIGINT or SIGTERM.
            130 | 143 | CONTROL_C_EXIT => Self::Stopped,
            _ => Self::Crashed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LogInstance {
    pub id: String,
    pub profile_name: String,
    pub status: LogInstanceStatus,
    pub exit_code: Option<i32>,
    /// Unix milliseconds.
    pub launched_at: f64,
    pub completed_at: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Stable position in the stream (not reused after trimming).
    pub id: u32,
    pub level: LogLevelKind,
    pub message: String,
    /// Unix milliseconds.
    pub timestamp: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LogFilter {
    /// `None` selects the launcher stream.
    pub instance_id: Option<String>,
    pub levels: Vec<LogLevelKind>,
    pub search: String,
    pub search_mode: LogSearchMode,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
pub struct LogLevelCounts {
    pub error: u32,
    pub warn: u32,
    pub info: u32,
    pub debug: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    /// Entries in the stream, before filtering.
    pub total: u32,
    /// Entries matching the filter; the virtual list's length.
    pub matching: u32,
    pub counts: LogLevelCounts,
    /// Position (within the matching entries) of `logs[0]`.
    pub offset: u32,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendLog {
    pub level: LogLevelKind,
    pub message: String,
    /// Unix milliseconds.
    pub timestamp: f64,
    /// Game instance the log belongs to; `None` for the launcher stream.
    pub instance_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct LogsUpdated {
    /// The launcher stream changed.
    launcher: bool,
    /// Game streams that changed.
    instances: Vec<String>,
    /// The instance list or an instance's status changed.
    instance_list: bool,
}

//? -------------------------
//? Storage
//? -------------------------

struct Entry {
    level: LogLevelKind,
    message: String,
    timestamp: i64,
}

#[derive(PartialEq, Eq)]
struct FilterKey {
    levels: [bool; 4],
    search: String,
    mode: LogSearchMode,
}

impl FilterKey {
    fn new(filter: &LogFilter) -> Self {
        let mut levels = [false; 4];

        for level in &filter.levels {
            levels[level.index()] = true;
        }

        Self { levels, search: filter.search.clone(), mode: filter.search_mode }
    }

    fn is_passthrough(&self) -> bool {
        self.levels.iter().all(|enabled| *enabled) && self.search.is_empty()
    }
}

enum Matcher {
    All,
    Contains(String),
    Fuzzy(Vec<char>),
    Regex(Regex),
}

impl Matcher {
    fn new(search: &str, mode: LogSearchMode) -> Self {
        if search.is_empty() {
            return Self::All;
        }

        match mode {
            LogSearchMode::Normal => Self::Contains(search.to_lowercase()),
            LogSearchMode::Fuzzy => Self::Fuzzy(search.to_lowercase().chars().collect()),
            // An invalid pattern (often mid-typing) falls back to a plain search.
            LogSearchMode::Regex => match RegexBuilder::new(search).case_insensitive(true).build() {
                Ok(regex) => Self::Regex(regex),
                Err(_) => Self::Contains(search.to_lowercase()),
            },
        }
    }

    fn matches(&self, message: &str) -> bool {
        match self {
            Self::All => true,
            Self::Contains(needle) => message.to_lowercase().contains(needle.as_str()),
            Self::Regex(regex) => regex.is_match(message),
            Self::Fuzzy(needle) => {
                let haystack = message.to_lowercase();

                if haystack.contains(needle.iter().collect::<String>().as_str()) {
                    return true;
                }

                // Same rule as the previous frontend search: at least 70% of the
                // needle's characters appear in order.
                let mut matched = 0;

                for character in haystack.chars() {
                    if matched == needle.len() {
                        break;
                    }

                    if character == needle[matched] {
                        matched += 1;
                    }
                }

                matched as f64 / needle.len() as f64 >= 0.7
            }
        }
    }
}

/// Matching entry ids for one filter, extended as new entries arrive.
struct FilterIndex {
    key: FilterKey,
    matcher: Matcher,
    ids: VecDeque<u32>,
    /// Next entry id to scan.
    scanned_to: u32,
}

struct Stream {
    entries: VecDeque<Entry>,
    /// Id of `entries[0]`.
    first_id: u32,
    capacity: usize,
    counts: [u32; 4],
    index: Option<FilterIndex>,
}

impl Stream {
    fn new(capacity: usize) -> Self {
        Self { entries: VecDeque::new(), first_id: 0, capacity, counts: [0; 4], index: None }
    }

    fn next_id(&self) -> u32 {
        self.first_id.wrapping_add(self.entries.len() as u32)
    }

    fn push(&mut self, entry: Entry) {
        self.counts[entry.level.index()] += 1;
        self.entries.push_back(entry);
        self.trim();
    }

    fn trim(&mut self) {
        while self.entries.len() > self.capacity {
            if let Some(removed) = self.entries.pop_front() {
                self.counts[removed.level.index()] = self.counts[removed.level.index()].saturating_sub(1);
                self.first_id = self.first_id.wrapping_add(1);
            }
        }
    }

    fn clear(&mut self) {
        self.first_id = self.next_id();
        self.entries.clear();
        self.counts = [0; 4];
        self.index = None;
    }

    fn entry(&self, id: u32) -> Option<&Entry> {
        self.entries.get(id.wrapping_sub(self.first_id) as usize)
    }

    fn to_dto(&self, id: u32) -> Option<LogEntry> {
        self.entry(id)
            .map(|entry| LogEntry { id, level: entry.level, message: entry.message.clone(), timestamp: entry.timestamp as f64 })
    }

    /// Returns the matching entry ids for `filter`, updating the cached index.
    fn matching_ids(&mut self, filter: &LogFilter) -> &VecDeque<u32> {
        let key = FilterKey::new(filter);

        if self.index.as_ref().is_none_or(|index| index.key != key) {
            let matcher = Matcher::new(&key.search, key.mode);
            self.index = Some(FilterIndex { key, matcher, ids: VecDeque::new(), scanned_to: self.first_id });
        }

        let first_id = self.first_id;
        let next_id = self.next_id();
        let entries = &self.entries;
        let index = self.index.as_mut().expect("index was just ensured");

        while index.ids.front().is_some_and(|id| *id < first_id) {
            index.ids.pop_front();
        }

        let mut id = index.scanned_to.max(first_id);

        while id < next_id {
            if let Some(entry) = entries.get((id - first_id) as usize) {
                if index.key.levels[entry.level.index()] && index.matcher.matches(&entry.message) {
                    index.ids.push_back(id);
                }
            }

            id += 1;
        }

        index.scanned_to = next_id;

        &index.ids
    }

    fn counts(&self) -> LogLevelCounts {
        LogLevelCounts { error: self.counts[0], warn: self.counts[1], info: self.counts[2], debug: self.counts[3] }
    }
}

struct GameStream {
    instance: LogInstance,
    stream: Stream,
}

struct Store {
    launcher: Stream,
    games: HashMap<String, GameStream>,
    /// Instance ids in launch order.
    order: Vec<String>,
    pending: Pending,
}

#[derive(Default)]
struct Pending {
    launcher: bool,
    instances: HashSet<String>,
    instance_list: bool,
}

impl Pending {
    fn is_empty(&self) -> bool {
        !self.launcher && self.instances.is_empty() && !self.instance_list
    }
}

fn store() -> MutexGuard<'static, Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();

    STORE
        .get_or_init(|| {
            start_notifier();

            Mutex::new(Store {
                launcher: Stream::new(DEFAULT_LAUNCHER_CAPACITY),
                games: HashMap::new(),
                order: Vec::new(),
                pending: Pending::default(),
            })
        })
        .lock()
        .expect("log store lock poisoned")
}

/// Emits batched change notifications so a burst of log lines costs one event.
fn start_notifier() {
    std::thread::Builder::new()
        .name("log-store-notifier".into())
        .spawn(|| loop {
            std::thread::sleep(NOTIFY_INTERVAL);

            let Ok(app) = crate::app_handle() else {
                continue;
            };

            let pending = {
                let mut store = store();

                if store.pending.is_empty() {
                    continue;
                }

                std::mem::take(&mut store.pending)
            };

            let _ = app.emit_to(
                "main",
                LOGS_UPDATED_EVENT,
                LogsUpdated {
                    launcher: pending.launcher,
                    instances: pending.instances.into_iter().collect(),
                    instance_list: pending.instance_list,
                },
            );
        })
        .expect("failed to start log store notifier");
}

fn truncate(message: &str) -> String {
    match message.char_indices().nth(MAX_MESSAGE_CHARS) {
        Some((cut, _)) => format!("{}… [truncated]", &message[..cut]),
        None => message.to_string(),
    }
}

impl Store {
    fn push_launcher(&mut self, level: LogLevelKind, message: &str, timestamp: i64) {
        self.launcher.push(Entry { level, message: truncate(message), timestamp });
        self.pending.launcher = true;
    }

    fn stream_mut(&mut self, instance_id: Option<&str>) -> Option<&mut Stream> {
        match instance_id {
            None => Some(&mut self.launcher),
            Some(id) => self.games.get_mut(id).map(|game| &mut game.stream),
        }
    }

    fn prune_finished(&mut self) {
        let finished: Vec<String> = self
            .order
            .iter()
            .filter(|id| self.games.get(*id).is_some_and(|game| !game.instance.status.is_active()))
            .cloned()
            .collect();

        let excess = finished.len().saturating_sub(MAX_FINISHED_INSTANCES);

        for id in finished.into_iter().take(excess) {
            self.remove_instance(&id);
        }
    }

    fn remove_instance(&mut self, id: &str) {
        self.games.remove(id);
        self.order.retain(|existing| existing != id);
        self.pending.instances.remove(id);
        self.pending.instance_list = true;
    }
}

//? -------------------------
//? Writers
//? -------------------------

/// Appends a launcher log (from `Logger`).
pub fn push(event: &LogEvent) {
    store().push_launcher(LogLevelKind::from(&event.level), &event.message, event.timestamp);
}

/// Appends logs sent by the frontend.
pub fn push_frontend(logs: Vec<FrontendLog>) {
    let mut store = store();

    for log in logs {
        let entry = Entry { level: log.level, message: truncate(&log.message), timestamp: log.timestamp as i64 };

        match log.instance_id.as_deref() {
            Some(id) if store.games.contains_key(id) => {
                if let Some(game) = store.games.get_mut(id) {
                    game.stream.push(entry);
                }

                store.pending.instances.insert(id.to_string());
            }
            _ => {
                store.launcher.push(entry);
                store.pending.launcher = true;
            }
        }
    }
}

/// Registers a launched game instance.
pub fn register_instance(id: &str, profile_name: &str) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut store = store();

    store.games.insert(
        id.to_string(),
        GameStream {
            instance: LogInstance {
                id: id.to_string(),
                profile_name: profile_name.to_string(),
                status: LogInstanceStatus::Launching,
                exit_code: None,
                launched_at: now as f64,
                completed_at: None,
            },
            stream: Stream::new(GAME_INSTANCE_CAPACITY),
        },
    );
    store.order.push(id.to_string());
    store.pending.instance_list = true;

    store.push_launcher(LogLevelKind::Info, &format!("Launching {profile_name}"), now);
}

/// Appends one line of game output.
pub fn push_game(id: &str, event: &LogEvent) {
    let mut store = store();

    let Some(game) = store.games.get_mut(id) else {
        return;
    };

    // There is no separate "started" signal; the first output line means it's up.
    let became_running = game.instance.status == LogInstanceStatus::Launching;

    if became_running {
        game.instance.status = LogInstanceStatus::Running;
    }

    game.stream
        .push(Entry { level: LogLevelKind::from(&event.level), message: truncate(&event.message), timestamp: event.timestamp });

    store.pending.instances.insert(id.to_string());
    store.pending.instance_list |= became_running;
}

/// Records a game's exit.
pub fn finish_instance(id: &str, exit_code: i32) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut store = store();

    let Some(game) = store.games.get_mut(id) else {
        return;
    };

    let status = LogInstanceStatus::from_exit_code(exit_code);

    game.instance.status = status;
    game.instance.exit_code = Some(exit_code);
    game.instance.completed_at = Some(now as f64);

    let description = match status {
        LogInstanceStatus::Closed => "completed normally",
        LogInstanceStatus::Stopped => "was stopped",
        _ => "crashed",
    };

    let level = if status == LogInstanceStatus::Crashed { LogLevelKind::Error } else { LogLevelKind::Info };
    let message = format!("Game process {description} (exit code: {exit_code})");

    store.pending.instance_list = true;
    store.push_launcher(level, &message, now);
    store.prune_finished();
}

/// Applies `logging.max_memory_logs` to the launcher stream.
pub fn set_launcher_capacity(capacity: usize) {
    let mut store = store();

    store.launcher.capacity = capacity.max(1);
    store.launcher.trim();
    store.pending.launcher = true;
}

//? -------------------------
//? Readers
//? -------------------------

pub fn instances() -> Vec<LogInstance> {
    let store = store();

    store.order.iter().filter_map(|id| store.games.get(id)).map(|game| game.instance.clone()).collect()
}

/// Returns `limit` matching entries starting at matching position `offset`.
/// An unknown instance yields an empty page.
pub fn query(filter: &LogFilter, offset: u32, limit: u32) -> LogPage {
    let mut store = store();

    let Some(stream) = store.stream_mut(filter.instance_id.as_deref()) else {
        return LogPage { total: 0, matching: 0, counts: LogLevelCounts::default(), offset: 0, logs: Vec::new() };
    };

    let limit = limit.min(MAX_PAGE_SIZE);
    let total = stream.entries.len() as u32;
    let counts = stream.counts();

    if FilterKey::new(filter).is_passthrough() {
        let offset = offset.min(total);
        let end = offset.saturating_add(limit).min(total);
        let logs = (offset..end).filter_map(|position| stream.to_dto(stream.first_id.wrapping_add(position))).collect();

        return LogPage { total, matching: total, counts, offset, logs };
    }

    let ids: Vec<u32> = {
        let matching = stream.matching_ids(filter);
        let offset = (offset as usize).min(matching.len());
        matching.iter().skip(offset).take(limit as usize).copied().collect()
    };

    let matching = stream.index.as_ref().map_or(0, |index| index.ids.len() as u32);
    let offset = offset.min(matching);
    let logs = ids.into_iter().filter_map(|id| stream.to_dto(id)).collect();

    LogPage { total, matching, counts, offset, logs }
}

/// All matching entries as plain text (for copying).
pub fn text(filter: &LogFilter) -> String {
    let mut store = store();

    let Some(stream) = store.stream_mut(filter.instance_id.as_deref()) else {
        return String::new();
    };

    let format = |entry: &Entry| {
        let time = chrono::DateTime::from_timestamp_millis(entry.timestamp)
            .map(|time| time.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
            .unwrap_or_default();
        let level = format!("{:?}", entry.level).to_uppercase();

        format!("[{time}] {level} {}", entry.message)
    };

    if FilterKey::new(filter).is_passthrough() {
        return stream.entries.iter().map(format).collect::<Vec<_>>().join("\n");
    }

    let ids: Vec<u32> = stream.matching_ids(filter).iter().copied().collect();

    ids.into_iter().filter_map(|id| stream.entry(id)).map(format).collect::<Vec<_>>().join("\n")
}

//? -------------------------
//? Maintenance
//? -------------------------

pub fn clear(instance_id: Option<&str>) {
    let mut store = store();

    if let Some(stream) = store.stream_mut(instance_id) {
        stream.clear();
    }

    match instance_id {
        None => store.pending.launcher = true,
        Some(id) => {
            store.pending.instances.insert(id.to_string());
        }
    }
}

/// Removes a finished instance. Returns false if it is unknown or still running.
pub fn close_instance(id: &str) -> bool {
    let mut store = store();

    if store.games.get(id).is_none_or(|game| game.instance.status.is_active()) {
        return false;
    }

    store.remove_instance(id);
    true
}

pub fn close_finished_instances() {
    let mut store = store();

    let finished: Vec<String> =
        store.games.values().filter(|game| !game.instance.status.is_active()).map(|game| game.instance.id.clone()).collect();

    for id in finished {
        store.remove_instance(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(levels: &[LogLevelKind], search: &str, mode: LogSearchMode) -> LogFilter {
        LogFilter { instance_id: None, levels: levels.to_vec(), search: search.to_string(), search_mode: mode }
    }

    fn push_entry(stream: &mut Stream, level: LogLevelKind, message: &str) {
        stream.push(Entry { level, message: message.to_string(), timestamp: 0 });
    }

    #[test]
    fn index_tracks_trimming_and_new_entries() {
        let mut stream = Stream::new(3);
        let errors = filter(&[LogLevelKind::Error], "", LogSearchMode::Normal);

        push_entry(&mut stream, LogLevelKind::Error, "a");
        push_entry(&mut stream, LogLevelKind::Info, "b");
        assert_eq!(stream.matching_ids(&errors).iter().copied().collect::<Vec<_>>(), vec![0]);

        push_entry(&mut stream, LogLevelKind::Error, "c");
        push_entry(&mut stream, LogLevelKind::Error, "d"); // trims "a"
        assert_eq!(stream.matching_ids(&errors).iter().copied().collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(stream.counts[LogLevelKind::Error.index()], 2);
    }

    #[test]
    fn search_modes() {
        assert!(Matcher::new("frge", LogSearchMode::Fuzzy).matches("Loading Forge mods"));
        assert!(!Matcher::new("frge", LogSearchMode::Normal).matches("Loading Forge mods"));
        assert!(Matcher::new("^load.*mods$", LogSearchMode::Regex).matches("Loading Forge mods"));
        assert!(Matcher::new("(", LogSearchMode::Regex).matches("a ( b"));
    }
}
