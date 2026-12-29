mod commands;
pub mod core;
pub mod dto;
pub mod state;
mod tray;
mod window;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{App, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

use crate::core::watcher::Watcher;
use crate::state::{AppState, now_ms};
use crate::window::Popup;

// Fixed until the settings screen exists (M6).
const SHORTCUT: &str = "Alt+V";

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
    tray::create(app).map_err(|e| format!("트레이 아이콘을 만들 수 없어 종료합니다.\n\n{e}"))?;
    let shortcut = app
        .global_shortcut()
        .on_shortcut(SHORTCUT, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                window::toggle(app);
            }
        });
    if shortcut.is_err() {
        // On its own thread, so that the app can already be used.
        std::thread::spawn(|| {
            show_warning(&format!(
                "다른 프로그램이 {SHORTCUT}를 쓰고 있어 단축키를 켤 수 없습니다. \
                 작업 표시줄의 ClipRefine 아이콘을 눌러 열 수 있습니다."
            ));
        });
    }
    // Without this, starting the app would look as if nothing happened.
    window::open(app.handle(), None);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First, so that a second instance ends before it touches the history.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::open(app, None);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Popup::default())
        .on_window_event(window::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::history::delete_item,
            commands::history::query_history,
            commands::history::toggle_pin,
            commands::paste::execute_paste,
            commands::paste::hide_popup,
            commands::refine::get_item_preview,
            commands::settings::toggle_pause,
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
