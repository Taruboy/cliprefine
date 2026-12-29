pub mod autostart;
mod commands;
pub mod core;
pub mod dto;
mod shortcut;
pub mod state;
mod tray;
mod window;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::http::{Response, StatusCode, header};
use tauri::{App, AppHandle, Emitter, Manager};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

use crate::core::images;
use crate::core::watcher::Watcher;
use crate::state::{AppState, COMPACT, SPOT, now_ms};
use crate::window::Popup;

/// Added to the command that Windows runs after signing in.
const HIDDEN: &str = "--hidden";

fn is_autostart(args: impl IntoIterator<Item: AsRef<str>>) -> bool {
    args.into_iter().any(|arg| arg.as_ref() == HIDDEN)
}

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
    let settings = state.settings();
    let compact = state.storage().value(COMPACT).ok().flatten();
    let spot = state.storage().value(SPOT).ok().flatten();
    let popup = app.state::<Popup>();
    popup
        .compact
        .store(compact.unwrap_or(false), Ordering::Relaxed);
    *popup.spot() = spot;
    if let Err(e) = window::set_theme(app.handle(), settings.theme) {
        eprintln!("the theme could not be applied: {e}");
    }

    let handle = app.handle().clone();
    let watcher = Watcher::start(state, move |id| {
        // Fails only while the app is closing, when nobody is listening anymore.
        let _ = handle.emit("clipboard:updated", id);
    })
    .map_err(|e| format!("클립보드를 감시할 수 없어 종료합니다.\n\n{e}"))?;
    app.manage(watcher);
    tray::create(app).map_err(|e| format!("트레이 아이콘을 만들 수 없어 종료합니다.\n\n{e}"))?;
    if let Err(reason) = shortcut::register(app.handle(), &settings.shortcut) {
        // On its own thread, so that the app can already be used. The popup stays closed, because
        // it would cover the warning.
        std::thread::spawn(move || {
            show_warning(&format!(
                "{reason}\n\n작업 표시줄의 ClipRefine 아이콘을 눌러 열 수 있고, \
                 설정에서 단축키를 바꿀 수 있습니다."
            ));
        });
    } else if !is_autostart(std::env::args()) {
        // Without this, starting the app would look as if nothing happened.
        window::open(app.handle(), None);
    }
    Ok(())
}

/// Answers the popup's request for an image. `no-store` keeps decrypted images off the disk.
fn serve_image(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let state = app.try_state::<Arc<AppState>>();
    let image = state.and_then(|state| state.image(path));
    let status = match image {
        Some(_) => StatusCode::OK,
        None => StatusCode::NOT_FOUND,
    };
    let mut response = Response::new(image.unwrap_or_default());
    *response.status_mut() = status;
    for (name, value) in [
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        let value = header::HeaderValue::from_static(value);
        response.headers_mut().insert(name, value);
    }
    response
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First, so that a second instance ends before it touches the history.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !is_autostart(args) {
                window::open(app, None);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Popup::default())
        .on_window_event(window::on_event)
        .register_asynchronous_uri_scheme_protocol(images::SCHEME, |context, request, responder| {
            // This runs on the main thread, and a large image takes a while to decrypt.
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(serve_image(&app, request.uri().path()));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::history::clear_history,
            commands::history::delete_item,
            commands::history::query_history,
            commands::history::toggle_pin,
            commands::paste::copy_secret,
            commands::paste::execute_paste,
            commands::paste::get_compact,
            commands::paste::hide_popup,
            commands::paste::keep_open,
            commands::paste::reset_position,
            commands::paste::set_compact,
            commands::paste::start_drag,
            commands::refine::get_item_preview,
            commands::settings::count_expired,
            commands::settings::get_settings,
            commands::settings::list_source_apps,
            commands::settings::toggle_pause,
            commands::settings::update_settings,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_hidden_only_when_windows_starts_it() {
        assert!(is_autostart(["cliprefine.exe", "--hidden"]));
        assert!(!is_autostart(["cliprefine.exe"]));
    }
}
