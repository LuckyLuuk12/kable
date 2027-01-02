//! Tracks the progress of operations the user started.
//!
//! [`run`] makes an operation an *activity*. Code inside it reports through
//! [`phase`], [`plan`] and [`Transfer`], which find the current activity through a
//! task-local and do nothing outside one. Background work therefore stays
//! invisible without having to know about activities.
//!
//! Tokio does not pass task-locals on to `tokio::spawn` or `spawn_blocking`, so
//! work started that way is not reported.

use std::{
    future::Future,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use api_types::activity::{Activity, ActivityDownload, ActivityState};
use tauri::Emitter;

/// Carries the full list of activities, as returned by [`list`].
const ACTIVITIES_UPDATED_EVENT: &str = "activities-updated";

/// Shortest time between two updates of the frontend.
const NOTIFY_INTERVAL: Duration = Duration::from_millis(100);

/// Period over which the download speed is measured.
const SPEED_WINDOW: Duration = Duration::from_millis(500);

/// Finished activities kept as history until Kable closes.
const MAX_FINISHED: usize = 20;

/// Downloads in flight listed by name per activity.
const MAX_LISTED_DOWNLOADS: usize = 5;

tokio::task_local! {
    static CURRENT: u32;
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry { entries: Vec::new(), last_id: 0, changed: false, notifying: false });

struct Registry {
    entries: Vec<Entry>,
    last_id: u32,
    changed: bool,
    notifying: bool,
}

struct Entry {
    id: u32,
    title: String,
    phase: Option<String>,
    state: ActivityState,
    error: Option<String>,

    /// Work that is known but has not started.
    planned_files: u32,
    planned_bytes: u64,
    files_done: u32,
    bytes_done: u64,
    transfers: Vec<TransferState>,
    /// Keeps the bar from moving backwards when more work turns up.
    highest_progress: f64,

    speed_since: Instant,
    speed_bytes: u64,
    bytes_per_second: f64,
}

struct TransferState {
    id: u32,
    name: String,
    size: Option<u64>,
    received: u64,
}

impl Entry {
    fn new(id: u32, title: String) -> Self {
        Self {
            id,
            title,
            phase: None,
            state: ActivityState::Running,
            error: None,
            planned_files: 0,
            planned_bytes: 0,
            files_done: 0,
            bytes_done: 0,
            transfers: Vec::new(),
            highest_progress: 0.0,
            speed_since: Instant::now(),
            speed_bytes: 0,
            bytes_per_second: 0.0,
        }
    }

    fn is_running(&self) -> bool {
        self.state == ActivityState::Running
    }

    fn start_phase(&mut self, phase: &str) {
        self.phase = Some(phase.to_string());
        self.planned_files = 0;
        self.planned_bytes = 0;
        self.files_done = 0;
        self.bytes_done = 0;
        self.highest_progress = 0.0;
    }

    fn finish(&mut self, error: Option<String>) {
        self.state = if error.is_some() { ActivityState::Failed } else { ActivityState::Succeeded };
        self.error = error;
        self.transfers.clear();
        self.bytes_per_second = 0.0;
    }

    /// Returns whether the displayed speed changed.
    fn update_speed(&mut self) -> bool {
        let elapsed = self.speed_since.elapsed();

        if !self.is_running() || elapsed < SPEED_WINDOW {
            return false;
        }

        let previous = self.bytes_per_second;
        self.bytes_per_second = self.speed_bytes as f64 / elapsed.as_secs_f64();
        self.speed_bytes = 0;
        self.speed_since = Instant::now();

        previous != self.bytes_per_second
    }

    fn snapshot(&mut self) -> Activity {
        let received: u64 = self.transfers.iter().map(|transfer| transfer.received).sum();
        let in_flight: u64 = self.transfers.iter().map(|transfer| transfer.size.unwrap_or(0).max(transfer.received)).sum();

        let bytes_done = self.bytes_done + received;
        let bytes_total = self.bytes_done + in_flight + self.planned_bytes;
        let files_total = self.files_done + self.transfers.len() as u32 + self.planned_files;

        // Bytes only tell how much is left when all sizes are known.
        let sizes_known =
            self.transfers.iter().all(|transfer| transfer.size.is_some()) && (self.planned_files == 0 || self.planned_bytes > 0);

        let progress = if files_total == 0 {
            None
        } else if bytes_total > 0 && sizes_known {
            Some(bytes_done as f64 / bytes_total as f64)
        } else if files_total > 1 {
            Some(f64::from(self.files_done) / f64::from(files_total))
        } else {
            None
        };

        let progress = progress.map(|progress| {
            self.highest_progress = self.highest_progress.max(progress.min(1.0));
            self.highest_progress
        });

        Activity {
            id: self.id,
            title: self.title.clone(),
            phase: self.phase.clone(),
            state: self.state,
            error: self.error.clone(),
            progress,
            bytes_done: bytes_done as f64,
            bytes_total: if sizes_known { bytes_total as f64 } else { 0.0 },
            files_done: self.files_done,
            files_total,
            bytes_per_second: self.bytes_per_second,
            downloads: self
                .transfers
                .iter()
                .take(MAX_LISTED_DOWNLOADS)
                .map(|transfer| ActivityDownload {
                    name: transfer.name.clone(),
                    bytes_done: transfer.received as f64,
                    bytes_total: transfer.size.map(|size| size as f64),
                })
                .collect(),
            active_downloads: self.transfers.len() as u32,
        }
    }
}

impl Registry {
    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    fn drop_old_entries(&mut self) {
        let mut excess = self.entries.iter().filter(|entry| !entry.is_running()).count().saturating_sub(MAX_FINISHED);

        // Entries are ordered by start, so the oldest finished ones come first.
        self.entries.retain(|entry| {
            let remove = excess > 0 && !entry.is_running();
            excess -= usize::from(remove);
            !remove
        });
    }

    fn snapshot(&mut self) -> Vec<Activity> {
        self.entries.iter_mut().rev().map(Entry::snapshot).collect()
    }
}

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().expect("activity registry lock poisoned")
}

/// Changes the registry and makes sure the frontend hears about it.
fn change<T>(update: impl FnOnce(&mut Registry) -> T) -> T {
    let mut registry = registry();
    let result = update(&mut registry);

    registry.changed = true;

    if !registry.notifying {
        registry.notifying = true;
        tauri::async_runtime::spawn(notify_frontend());
    }

    result
}

fn change_entry(id: u32, update: impl FnOnce(&mut Entry)) {
    change(|registry| {
        if let Some(entry) = registry.entries.iter_mut().find(|entry| entry.id == id) {
            update(entry);
        }
    });
}

/// Sends batched updates for as long as activities are running.
async fn notify_frontend() {
    loop {
        tokio::time::sleep(NOTIFY_INTERVAL).await;

        let activities = {
            let mut registry = registry();

            let registry = &mut *registry;

            for entry in &mut registry.entries {
                registry.changed |= entry.update_speed();
            }

            if !std::mem::take(&mut registry.changed) {
                if registry.entries.iter().any(Entry::is_running) {
                    continue;
                }

                registry.notifying = false;
                return;
            }

            registry.snapshot()
        };

        if let Ok(app) = crate::app_handle() {
            let _ = app.emit_to("main", ACTIVITIES_UPDATED_EVENT, activities);
        }
    }
}

/// Finishes an activity, also when its operation is cancelled or panics.
struct Running {
    id: u32,
    finished: bool,
}

impl Running {
    fn start(title: String) -> Self {
        let id = change(|registry| {
            let id = registry.next_id();
            registry.entries.push(Entry::new(id, title));
            id
        });

        Self { id, finished: false }
    }

    fn finish(mut self, error: Option<String>) {
        self.finished = true;
        self.end(error);
    }

    fn end(&self, error: Option<String>) {
        change(|registry| {
            if let Some(entry) = registry.entries.iter_mut().find(|entry| entry.id == self.id) {
                entry.finish(error);
            }

            registry.drop_old_entries();
        });
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !self.finished {
            self.end(Some("The operation was interrupted".to_string()));
        }
    }
}

/// Runs an operation as an activity that is visible to the user.
///
/// Inside another activity the operation simply becomes part of that one.
pub async fn run<T>(title: impl Into<String>, operation: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    if current().is_some() {
        return operation.await;
    }

    let running = Running::start(title.into());
    let result = CURRENT.scope(running.id, operation).await;

    running.finish(result.as_ref().err().cloned());

    result
}

fn current() -> Option<u32> {
    CURRENT.try_with(|id| *id).ok()
}

/// Names the next step of the current activity and starts its progress at zero.
pub fn phase(name: &str) {
    if let Some(id) = current() {
        change_entry(id, |entry| entry.start_phase(name));
    }
}

/// Announces the downloads the current phase still has to start.
///
/// Every [`Transfer`] takes its part off the plan. Call this again to correct
/// the plan, for example after skipping a file. Progress is counted in files when
/// `bytes` is zero, for sizes that are not known in advance.
pub fn plan(files: usize, bytes: u64) {
    if let Some(id) = current() {
        change_entry(id, |entry| {
            entry.planned_files = files as u32;
            entry.planned_bytes = bytes;
        });
    }
}

/// Takes one file off the plan that turned out not to need a download.
pub fn skip(size: Option<u64>) {
    if let Some(id) = current() {
        change_entry(id, |entry| {
            entry.planned_files = entry.planned_files.saturating_sub(1);
            entry.planned_bytes = entry.planned_bytes.saturating_sub(size.unwrap_or(0));
        });
    }
}

/// Counts one planned item as finished, for work that is not a [`Transfer`].
///
/// Does nothing when the current phase has no plan, or has finished it already.
pub fn done() {
    if let Some(id) = current() {
        change_entry(id, |entry| {
            if entry.planned_files > 0 {
                entry.planned_files -= 1;
                entry.files_done += 1;
            }
        });
    }
}

/// Lists all activities, newest first.
pub fn list() -> Vec<Activity> {
    registry().snapshot()
}

/// Removes finished activities from the history.
pub fn clear_finished() {
    change(|registry| registry.entries.retain(Entry::is_running));
}

/// A download that reports to the current activity.
///
/// Dropping it without calling [`Transfer::finish`] takes its progress back, so
/// that a retry does not count twice.
pub struct Transfer {
    /// The activity and transfer ID, or nothing outside an activity.
    ids: Option<(u32, u32)>,
    planned_bytes: u64,
}

impl Transfer {
    /// `planned_size` is the size announced to [`plan`], `size` the best known one.
    pub fn start(name: &str, planned_size: Option<u64>, size: Option<u64>) -> Self {
        let planned_bytes = planned_size.unwrap_or(0);

        let ids = current().map(|activity_id| {
            let transfer_id = change(|registry| {
                let id = registry.next_id();

                if let Some(entry) = registry.entries.iter_mut().find(|entry| entry.id == activity_id) {
                    entry.planned_files = entry.planned_files.saturating_sub(1);
                    entry.planned_bytes = entry.planned_bytes.saturating_sub(planned_bytes);
                    entry.transfers.push(TransferState { id, name: name.to_string(), size, received: 0 });
                }

                id
            });

            (activity_id, transfer_id)
        });

        Self { ids, planned_bytes }
    }

    pub fn advance(&self, bytes: usize) {
        if let Some((activity_id, transfer_id)) = self.ids {
            change_entry(activity_id, |entry| {
                entry.speed_bytes += bytes as u64;

                if let Some(transfer) = entry.transfers.iter_mut().find(|transfer| transfer.id == transfer_id) {
                    transfer.received += bytes as u64;
                }
            });
        }
    }

    /// Corrects the size, for downloads that only tell it after they started.
    pub fn set_size(&self, size: u64) {
        if let Some((activity_id, transfer_id)) = self.ids {
            change_entry(activity_id, |entry| {
                if let Some(transfer) = entry.transfers.iter_mut().find(|transfer| transfer.id == transfer_id) {
                    transfer.size = Some(size);
                }
            });
        }
    }

    pub fn finish(mut self) {
        self.end(|entry, transfer| {
            entry.files_done += 1;
            entry.bytes_done += transfer.received;
        });
    }

    fn end(&mut self, settle: impl FnOnce(&mut Entry, TransferState)) {
        if let Some((activity_id, transfer_id)) = self.ids.take() {
            change_entry(activity_id, |entry| {
                if let Some(index) = entry.transfers.iter().position(|transfer| transfer.id == transfer_id) {
                    let transfer = entry.transfers.remove(index);
                    settle(entry, transfer);
                }
            });
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let planned_bytes = self.planned_bytes;

        self.end(|entry, _| {
            entry.planned_files += 1;
            entry.planned_bytes += planned_bytes;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(title: &str) -> Activity {
        list().into_iter().find(|activity| activity.title == title).expect("activity is listed")
    }

    #[tokio::test]
    async fn progress_follows_planned_transfers() {
        let result = run("progress", async {
            phase("Downloading");
            plan(2, 100);
            assert_eq!(find("progress").progress, Some(0.0));

            let first = Transfer::start("first", Some(75), Some(75));
            first.advance(50);
            assert_eq!(find("progress").progress, Some(0.5));
            first.finish();

            let activity = find("progress");
            assert_eq!((activity.files_done, activity.files_total, activity.active_downloads), (1, 2, 0));

            // A failed attempt is taken back, but the bar stays where it was.
            let failed = Transfer::start("second", Some(25), Some(25));
            failed.advance(25);
            let highest = find("progress").progress;
            drop(failed);

            let activity = find("progress");
            assert_eq!((activity.files_done, activity.files_total), (1, 2));
            assert_eq!(activity.progress, highest);

            phase("Starting");
            assert_eq!(find("progress").progress, None);

            Ok(())
        })
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(find("progress").state, ActivityState::Succeeded);
    }

    #[tokio::test]
    async fn files_are_counted_when_sizes_are_unknown() {
        let result = run("unknown sizes", async {
            phase("Updating");
            plan(4, 0);
            let first = Transfer::start("first", Some(10), Some(10));
            first.advance(10);
            first.finish();
            assert_eq!(find("unknown sizes").progress, Some(0.25));
            Ok(())
        })
        .await;

        assert_eq!(result, Ok(()));
    }

    #[tokio::test]
    async fn planned_items_without_a_download_are_counted() {
        let result = run("items", async {
            done();
            assert_eq!(find("items").files_total, 0, "without a plan there is nothing to count");

            phase("Checking");
            plan(4, 0);
            done();
            assert_eq!(find("items").progress, Some(0.25));

            let transfer = Transfer::start("download", None, None);
            transfer.set_size(10);
            assert_eq!(find("items").downloads[0].bytes_total, Some(10.0));
            Ok(())
        })
        .await;

        assert_eq!(result, Ok(()));
    }

    #[tokio::test]
    async fn failures_and_cancellations_end_the_activity() {
        let result = run("failing", async { Err::<(), _>("no network".to_string()) }).await;
        assert!(result.is_err());

        let activity = find("failing");
        assert_eq!((activity.state, activity.error.as_deref()), (ActivityState::Failed, Some("no network")));

        let cancelled = tokio::time::timeout(Duration::from_millis(10), run("cancelled", std::future::pending::<Result<(), String>>()));
        assert!(cancelled.await.is_err());
        assert_eq!(find("cancelled").state, ActivityState::Failed);
    }

    #[tokio::test]
    async fn nested_operations_join_the_outer_activity() {
        let result = run("outer", async { run("inner", async { Ok(1) }).await }).await;

        assert_eq!(result, Ok(1));
        assert!(list().iter().all(|activity| activity.title != "inner"));
    }

    #[test]
    fn reporting_outside_an_activity_does_nothing() {
        phase("ignored");
        plan(1, 1);
        Transfer::start("ignored", None, None).finish();
        assert!(list().iter().all(|activity| activity.phase.as_deref() != Some("ignored")));
    }
}
