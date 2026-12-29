//! Commands for browsing and changing the history.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use crate::dto::{ClipboardItemDto, Filter};
use crate::state::AppState;

const MAX_PAGE: u32 = 2000;

/// Runs off the main thread, so that a busy database cannot freeze the window.
#[tauri::command(async)]
pub fn query_history(
    state: State<'_, Arc<AppState>>,
    text: String,
    filter: Filter,
    limit: u32,
    offset: u32,
) -> Result<Vec<ClipboardItemDto>, String> {
    state
        .storage()
        .query(&text, filter, limit.min(MAX_PAGE), offset)
        .map_err(|e| e.to_string())
}

/// Returns whether the item is pinned now.
#[tauri::command(async)]
pub fn toggle_pin(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: i64,
) -> Result<bool, String> {
    let toggled = state.storage().toggle_pin(id).map_err(|e| e.to_string())?;
    let is_pinned = toggled.ok_or("항목을 찾을 수 없습니다.")?;
    announce(&app);
    Ok(is_pinned)
}

/// Deleting an item that is already gone is fine.
#[tauri::command(async)]
pub fn delete_item(app: AppHandle, state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    state.delete(id).map_err(|e| e.to_string())?;
    announce(&app);
    Ok(())
}

/// Keeps pinned items.
#[tauri::command(async)]
pub fn clear_history(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clear().map_err(|e| e.to_string())?;
    announce(&app);
    Ok(())
}

/// Makes the page load the list again.
pub fn announce(app: &AppHandle) {
    // Fails only while the app is closing, when nobody is listening anymore.
    let _ = app.emit("clipboard:updated", ());
}
