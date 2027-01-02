use std::sync::OnceLock;

// Re-export procedural macros from the separate kable-macros crate
// The actual macro implementations are in `../kable-macros/src/lib.rs`
pub use kable_macros::*;
// Shared DTOs live in api-types.
mod api;
#[cfg(test)]
mod tests;
pub mod typegen; // API should not be accessible outside this crate/file as this is the only place we should register Tauri commands.
pub use api_types::*;
pub use features::logging::Logger;
use tauri::AppHandle;

// Module declarations
pub mod constants;
pub mod features;
pub mod integrations;

#[macro_use]
pub mod system;

// ! A GLOBAL APP HANDLE - used for emitting events & avoiding passing it around everywhere.
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

pub fn set_app_handle(handle: &AppHandle) {
    APP_HANDLE.set(handle.clone()).ok();
}

pub fn app_handle() -> Result<AppHandle, String> {
    APP_HANDLE.get().cloned().ok_or_else(|| "App Handle has not been initialized".into())
}

/// ? This starts the Tauri application
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cli_args = crate::features::cli::args::parse_args();
    let is_cli_launch = cli_args.launch_profile.is_some();

    tauri::Builder::default()
        .setup(move |app| {
            set_app_handle(app.handle());
            Logger::init();

            if is_cli_launch {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    match crate::features::cli::args::handle_args(cli_args).await {
                        Ok(true) => {}
                        Ok(false) => app_handle.exit(0),
                        Err(error) => {
                            eprintln!("Error handling CLI arguments: {error}");
                            crate::system::fs::write_startup_error(&error.to_string())
                                .unwrap_or_else(|error| eprintln!("Error writing startup error: {error}"));
                            app_handle.exit(1);
                        }
                    }
                });
            } else if let Err(error) = tauri::async_runtime::block_on(crate::features::cli::args::handle_args(cli_args)) {
                eprintln!("Error handling CLI arguments: {error}");
                crate::system::fs::write_startup_error(&error.to_string())
                    .unwrap_or_else(|error| eprintln!("Error writing startup error: {error}"));
                app.handle().exit(1);
            }

            // An installer closes Kable, which a launched game still needs.
            if !is_cli_launch {
                tauri::async_runtime::spawn(async {
                    if let Err(error) = crate::features::updater::launch_pending_update().await {
                        Logger::error_global(&format!("[STARTUP] Failed to install pending update: {error}"), None);
                    }
                });
            }

            if let Err(error) = crate::features::discord::initialize() {
                Logger::warn_global(&format!("[STARTUP] Discord initialization failed: {error}"), None);
            }

            tauri::async_runtime::spawn(async {
                if let Err(error) = crate::features::advanced::symlink::restore().await {
                    Logger::warn_global(&format!("[STARTUP] Failed to restore custom symlinks: {error}"), None);
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            // Clean up symlinks when the main window is closed
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                if window.label() == "main" {
                    // Clear Discord presence immediately (blocking to ensure it completes)
                    let _ = crate::features::discord::clear().map_err(|e| {
                        Logger::warn_global(&format!("[SHUTDOWN] Failed to clear Discord RPC: {}", e), None);
                    });
                    let _ = crate::features::discord::disconnect().map_err(|e| {
                        Logger::warn_global(&format!("[SHUTDOWN] Failed to disconnect Discord RPC: {}", e), None);
                    });
                    // Spawn a background task to clean up symlinks asynchronously
                    tauri::async_runtime::spawn(async { crate::features::advanced::symlink::cleanup().await });
                }
            }
        })
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            // TODO: make sure all commands are registered in lib.rs AND in typegen module
            // #region Accounts
            api::start_authentication,
            api::complete_authentication,
            api::cancel_authentication,
            api::list_accounts,
            api::add_account,
            api::remove_account,
            api::set_active_account,
            api::get_active_account,
            api::refresh_account,
            // #endregion Accounts
            // #region Cache
            api::list_entries,
            api::invalidate_entry,
            api::invalidate_namespace,
            api::invalidate_memory,
            api::invalidate_all,
            // #endregion Cache
            // #region Customization
            api::get_icon_templates,
            api::save_custom_icon_template,
            api::delete_custom_icon_template,
            api::open_icons_directory,
            api::resolve_image_path,
            api::get_settings,
            api::set_settings,
            api::list_soundpacks,
            api::get_soundpack_metadata,
            api::load_soundpack_file,
            api::import_soundpack_zip,
            api::get_sounds_directory_path,
            api::open_sounds_directory,
            api::list_css_themes,
            api::load_css,
            api::save_css_theme,
            api::delete_css_theme,
            api::open_css_themes_directory,
            // #endregion Customization
            // #region Discord
            api::initialize_discord_rpc,
            api::set_discord_enabled,
            api::set_discord_playing,
            api::set_discord_browsing,
            api::clear_discord_playing,
            api::clear_discord_presence,
            api::disconnect_discord,
            // #endregion Discord
            // #region Launcher
            api::launch_game,
            api::auto_detect_java,
            api::get_java_path,
            // #endregion Launcher
            // #region Profiles
            api::get_profiles,
            api::get_profile,
            api::create_profile,
            api::modify_profile,
            api::list_loader_versions,
            api::delete_profile,
            api::get_removed_profile_statistics,
            api::get_versions,
            api::refresh_versions,
            api::toggle_project,
            api::toggle_favorite,
            api::is_project_enabled,
            api::export_profile,
            api::create_desktop_shortcut,
            // #endregion Profiles
            // #region Projects
            api::browse,
            api::list_activities,
            api::clear_finished_activities,
            api::list_profile_projects,
            api::remove_project,
            api::add_project_to_profile,
            api::check_for_update,
            api::check_for_updates,
            api::get_project_versions,
            api::get_latest_compatible_version,
            api::update_project,
            api::update_all_projects,
            api::check_mod_compatibility,
            api::apply_compatibility_changes,
            api::get_modrinth_categories,
            api::get_modrinth_loaders,
            api::get_modrinth_game_versions,
            api::get_modrinth_project_types,
            api::get_modrinth_side_types,
            api::resolve_project_dependencies,
            api::list_profile_projects_with_status,
            api::list_liked_projects,
            api::like_project,
            api::unlike_project,
            api::toggle_like,
            // #endregion Projects
            // #region Skins
            api::load_skins,
            api::get_player_profile,
            api::get_current_skin_info,
            api::get_all_account_skins,
            api::get_local_skins,
            api::upload_skin_to_account,
            api::modify_skin_by_id,
            api::remove_skin_by_id,
            api::apply_account_skin,
            api::change_skin_model,
            api::get_active_cape,
            api::apply_cape,
            api::download_skin_from_url,
            // #endregion Skins
            // #region Symlinks
            api::check_symlink_support,
            api::get_symlinks,
            api::runtime_symlinks,
            api::runtime_symlinks_for_profile,
            api::create,
            api::remove,
            api::toggle,
            api::update,
            api::create_runtime_symlink,
            api::reconcile_runtime_symlinks,
            api::cleanup_profile_symlinks,
            // #endregion Symlinks
            // #region System
            api::open_url,
            api::open_path,
            api::get_max_ram,
            api::open_developer_settings,
            api::is_dev,
            api::minimize_to_tray,
            api::restore_from_tray,
            api::query_logs,
            api::get_logs_text,
            api::list_log_instances,
            api::append_frontend_logs,
            api::clear_logs,
            api::close_log_instance,
            api::close_finished_log_instances,
            // #endregion System
            // #region Updater
            api::check_launcher_updates,
            api::install_launcher_update,
            api::download_launcher_update,
            api::apply_downloaded_update,
            api::get_current_version,
            // #endregion Updater
            // #region Worlds
            api::load_worlds,
            api::load_world,
            api::load_world_level,
            api::load_world_players,
            api::load_world_player,
            api::load_world_dimensions,
            api::load_world_region_storage,
            api::load_world_datapacks,
            api::load_world_nbt,
            // #endregion Worlds
        ])
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
