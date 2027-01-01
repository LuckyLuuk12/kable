//! Progress of operations the user started, shown in the titlebar.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    Running,
    Succeeded,
    Failed,
}

/// One operation the user started, such as launching a profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Activity {
    pub id: u32,
    pub title: String,
    /// What the operation is doing right now
    pub phase: Option<String>,
    pub state: ActivityState,
    /// Why the operation failed
    pub error: Option<String>,
    /// Completed fraction (0 to 1) of the current phase, if it can be measured
    pub progress: Option<f64>,
    pub bytes_done: f64,
    /// Zero when unknown
    pub bytes_total: f64,
    pub files_done: u32,
    /// Zero when nothing is downloaded in the current phase
    pub files_total: u32,
    pub bytes_per_second: f64,
    /// The longest-running downloads in flight, see `active_downloads` for their number
    pub downloads: Vec<ActivityDownload>,
    pub active_downloads: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ActivityDownload {
    pub name: String,
    pub bytes_done: f64,
    pub bytes_total: Option<f64>,
}
