use api_types::activity::Activity;

use crate::system::activity;

/// Lists running and recently finished activities, newest first.
///
/// Changes are announced with the `activities-updated` event, which carries the same list.
#[tauri::command]
#[specta::specta]
pub async fn list_activities() -> Result<Vec<Activity>, String> {
    Ok(activity::list())
}

/// Removes finished activities from the list.
#[tauri::command]
#[specta::specta]
pub async fn clear_finished_activities() -> Result<(), String> {
    activity::clear_finished();
    Ok(())
}
