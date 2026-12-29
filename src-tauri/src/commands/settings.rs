//! Commands for how the app behaves.

use tauri::AppHandle;

use crate::tray;

/// Returns whether capturing is paused now.
#[tauri::command(async)]
pub fn toggle_pause(app: AppHandle) -> Result<bool, String> {
    Ok(tray::toggle_pause(&app))
}
