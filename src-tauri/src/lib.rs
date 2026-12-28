mod commands;
pub mod core;
pub mod dto;
pub mod state;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{App, Emitter, Manager};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

use crate::core::watcher::Watcher;
use crate::state::{AppState, now_ms};

fn show_warning(message: &str) {
    // SAFETY: both strings outlive the call, which blocks until the box is closed.
    unsafe {
        MessageBoxW(
            HWND::default(),
            &HSTRING::from(message),
            w!("ClipRefine"),
            MB_OK | MB_ICONWARNING,
        );
    }
}

fn open_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA 폴더를 찾을 수 없습니다.")?;
    let (state, locked_dir) = AppState::open(&PathBuf::from(local).join("ClipRefine"), now_ms())?;
    if let Some(dir) = locked_dir {
        show_warning(&format!(
            "이전 기록을 열 수 없어 따로 보관하고 새로 시작했습니다.\n\n{}",
            dir.display()
        ));
    }
    Ok(state)
}

fn start(app: &App) -> Result<(), String> {
    let state =
        open_state().map_err(|e| format!("클립보드 기록을 열 수 없어 종료합니다.\n\n{e}"))?;
    let state = Arc::new(state);
    app.manage(state.clone());

    let handle = app.handle().clone();
    let watcher = Watcher::start(state, move |id| {
        // Fails only while the app is closing, when nobody is listening anymore.
        let _ = handle.emit("clipboard:updated", id);
    })
    .map_err(|e| format!("클립보드를 감시할 수 없어 종료합니다.\n\n{e}"))?;
    app.manage(watcher);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::history::query_history,
            commands::refine::get_item_preview,
        ])
        .setup(|app| {
            if let Err(message) = start(app) {
                show_warning(&message);
                std::process::exit(1);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
