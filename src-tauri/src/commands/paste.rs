//! Commands for pasting an item, and for moving, folding and closing the popup.

use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError, TryLockError};
use std::thread::sleep;
use std::time::Duration;

use tauri::{AppHandle, State};
use windows::Win32::Foundation::HWND;

use crate::commands::history::announce;
use crate::core::clipboard::Clipboard;
use crate::core::paster::{self, Formats};
use crate::dto::{PasteMode, PasteOutcome};
use crate::state::{AppState, COMPACT, now_ms};
use crate::window::{self, Popup};

/// Other programs that hold the clipboard usually let go sooner.
const OPEN_PATIENCE: Duration = Duration::from_millis(100);

/// The popup stays open when the item is only copied, so that it can say so.
#[tauri::command(async)]
pub fn execute_paste(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    popup: State<'_, Popup>,
    id: i64,
    mode: PasteMode,
) -> Result<PasteOutcome, String> {
    let _pasting = match popup.pasting.try_lock() {
        Err(TryLockError::WouldBlock) => return Err("이미 붙여넣는 중입니다.".into()),
        Err(TryLockError::Poisoned(lock)) => lock.into_inner(),
        Ok(lock) => lock,
    };
    // Read first: preparing a large image takes long enough to close or reopen the popup.
    let (session, target) = popup.current();
    let formats = paster::formats(&state, id, &mode)?;
    copy(&app, &formats)?;

    let used = state.storage().mark_used(id, now_ms());
    match used {
        Ok(_) => announce(&app),
        Err(e) => eprintln!("a pasted item was not moved to the top: {e}"),
    }

    let Some(target) = target else {
        return Ok(PasteOutcome::Copied);
    };
    let is_wanted = || popup.is_current(session);
    if matches!(mode, PasteMode::CopyOnly) || !paster::focus(target, is_wanted) {
        return Ok(PasteOutcome::Copied);
    }
    window::hide(&app);
    // Gives the target time to put its cursor back.
    let delay = state.settings().paste_delay_ms;
    sleep(Duration::from_millis(delay.into()));
    Ok(if paster::paste_into(target) {
        PasteOutcome::Pasted
    } else {
        PasteOutcome::Copied
    })
}

/// Copies a part of a revealed item, as private as the item itself.
#[tauri::command(async)]
pub fn copy_secret(app: AppHandle, popup: State<'_, Popup>, text: String) -> Result<(), String> {
    let _pasting = popup.pasting.lock().unwrap_or_else(PoisonError::into_inner);
    copy(&app, &paster::secret_formats(text))
}

/// The clipboard is closed again when this returns, so the target can read it.
fn copy(app: &AppHandle, formats: &Formats) -> Result<(), String> {
    let owner = window::find(app).ok_or("창을 찾을 수 없습니다.")?;
    let owner = HWND(owner.hwnd().map_err(|e| e.to_string())?.0);
    let clipboard = Clipboard::open(owner, OPEN_PATIENCE)
        .ok_or("다른 프로그램이 클립보드를 쓰고 있습니다. 다시 시도해 주세요.")?;
    clipboard
        .replace(formats)
        .map_err(|e| format!("클립보드에 쓰지 못했습니다. {e}"))
}

/// Folds the preview away, or shows it again.
#[tauri::command(async)]
pub fn set_compact(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    compact: bool,
) -> Result<(), String> {
    // Only the next start would miss it.
    if let Err(e) = state.storage().set_value(COMPACT, &compact, now_ms()) {
        eprintln!("the size of the popup was not saved: {e}");
    }
    window::set_compact(&app, compact).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_compact(popup: State<'_, Popup>) -> Result<bool, String> {
    Ok(popup.compact.load(Ordering::Relaxed))
}

/// Not `async`: the mouse button is still down, and the window must follow it at once.
#[tauri::command]
pub fn start_drag(app: AppHandle) -> Result<(), String> {
    window::start_drag(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_position(app: AppHandle) -> Result<(), String> {
    window::reset_position(&app).map_err(|e| e.to_string())
}

/// Keeps the popup open while another window is used, until it is closed or opened again.
/// Not `async`, so that two calls cannot change places.
#[tauri::command]
pub fn keep_open(popup: State<'_, Popup>, keep: bool) -> Result<(), String> {
    popup.keep_open(keep);
    Ok(())
}

/// Waits for the Esc that closes the popup, so that the other window does not receive it too.
#[tauri::command(async)]
pub fn hide_popup(app: AppHandle, popup: State<'_, Popup>) -> Result<(), String> {
    let (session, _) = popup.current();
    paster::wait_for_escape();
    if popup.is_current(session) {
        window::dismiss(&app);
    }
    Ok(())
}
