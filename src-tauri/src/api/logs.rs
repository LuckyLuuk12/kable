use crate::features::logging::store::{self, FrontendLog, LogFilter, LogInstance, LogPage};

#[tauri::command(async)]
#[specta::specta]
pub fn query_logs(filter: LogFilter, offset: u32, limit: u32) -> Result<LogPage, String> {
    Ok(store::query(&filter, offset, limit))
}

#[tauri::command(async)]
#[specta::specta]
pub fn get_logs_text(filter: LogFilter) -> Result<String, String> {
    Ok(store::text(&filter))
}

#[tauri::command(async)]
#[specta::specta]
pub fn list_log_instances() -> Result<Vec<LogInstance>, String> {
    Ok(store::instances())
}

#[tauri::command(async)]
#[specta::specta]
pub fn append_frontend_logs(logs: Vec<FrontendLog>) -> Result<(), String> {
    store::push_frontend(logs);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn clear_logs(instance_id: Option<String>) -> Result<(), String> {
    store::clear(instance_id.as_deref());
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn close_log_instance(instance_id: String) -> Result<bool, String> {
    Ok(store::close_instance(&instance_id))
}

#[tauri::command(async)]
#[specta::specta]
pub fn close_finished_log_instances() -> Result<(), String> {
    store::close_finished_instances();
    Ok(())
}
