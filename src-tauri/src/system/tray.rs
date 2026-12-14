//! System tray support for "Minimize to Tray".
//!
//! The tray icon only exists while the main window is hidden in the tray: it is
//! created when minimizing to the tray and removed again when the window is restored.

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const TRAY_ID: &str = "kable-tray";
const MAIN_WINDOW: &str = "main";
const MENU_SHOW: &str = "tray-show";
const MENU_QUIT: &str = "tray-quit";

/// Hides the main window and shows a tray icon that restores it.
pub fn minimize_to_tray() -> Result<(), String> {
    let app = crate::app_handle()?;

    let window = app.get_webview_window(MAIN_WINDOW).ok_or_else(|| "Main window not found".to_string())?;

    if app.tray_by_id(TRAY_ID).is_none() {
        build_tray(&app)?;
    }

    window.hide().map_err(|e| format!("Failed to hide main window: {e}"))
}

/// Shows and focuses the main window and removes the tray icon, if any.
pub fn restore_from_tray() -> Result<(), String> {
    restore(&crate::app_handle()?)
}

fn restore(app: &AppHandle) -> Result<(), String> {
    let window = app.get_webview_window(MAIN_WINDOW).ok_or_else(|| "Main window not found".to_string())?;

    window.show().map_err(|e| format!("Failed to show main window: {e}"))?;
    window.unminimize().map_err(|e| format!("Failed to unminimize main window: {e}"))?;
    window.set_focus().map_err(|e| format!("Failed to focus main window: {e}"))?;

    let _ = app.remove_tray_by_id(TRAY_ID);

    Ok(())
}

fn build_tray(app: &AppHandle) -> Result<(), String> {
    let show = MenuItem::with_id(app, MENU_SHOW, "Open Kable", true, None::<&str>).map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit Kable", true, None::<&str>).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(app, &[&show, &quit]).map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Kable")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_SHOW => {
                let _ = restore(app);
            }
            MENU_QUIT => {
                // Close (rather than exit) so the regular shutdown handler runs.
                if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                    let _ = app.remove_tray_by_id(TRAY_ID);
                    let _ = window.close();
                } else {
                    app.exit(0);
                }
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let _ = restore(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app).map_err(|e| format!("Failed to create tray icon: {e}"))?;

    Ok(())
}
