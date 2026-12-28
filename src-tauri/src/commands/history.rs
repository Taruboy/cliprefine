//! Commands for browsing the history.

use std::sync::Arc;

use tauri::State;

use crate::dto::{ClipboardItemDto, Filter};
use crate::state::AppState;

const MAX_PAGE: u32 = 200;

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
