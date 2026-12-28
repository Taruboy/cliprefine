//! Commands for refining one item.

use std::sync::Arc;

use tauri::State;

use crate::core::preview;
use crate::dto::ItemPreviewDto;
use crate::state::AppState;

/// Runs off the main thread, and holds the history only while reading the item.
#[tauri::command(async)]
pub fn get_item_preview(
    state: State<'_, Arc<AppState>>,
    id: i64,
    reveal: bool,
) -> Result<ItemPreviewDto, String> {
    let stored = state.storage().get(id).map_err(|e| e.to_string())?;
    let stored = stored.ok_or("항목을 찾을 수 없습니다.")?;
    Ok(preview::build(stored, reveal))
}
