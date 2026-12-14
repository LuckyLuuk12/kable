use crate::system::{fs, java, net, processes, tray};

#[tauri::command]
#[specta::specta]
pub async fn open_url(url: String) -> Result<(), String> {
    net::open_url(url).await
}

#[tauri::command]
#[specta::specta]
pub async fn open_path(path: String) -> Result<(), String> {
    fs::open_path(path).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_max_ram() -> Result<u32, String> {
    java::get_max_ram().await
}

#[tauri::command]
#[specta::specta]
pub fn open_developer_settings() -> Result<(), String> {
    processes::open_developer_settings()
}

#[tauri::command]
#[specta::specta]
pub async fn is_dev() -> Result<bool, String> {
    Ok(cfg!(debug_assertions))
}

#[tauri::command]
#[specta::specta]
pub fn minimize_to_tray() -> Result<(), String> {
    tray::minimize_to_tray()
}

#[tauri::command]
#[specta::specta]
pub fn restore_from_tray() -> Result<(), String> {
    tray::restore_from_tray()
}
