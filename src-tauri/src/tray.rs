//! The icon that keeps the app reachable while its window is hidden.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, Wry};

use crate::state::AppState;
use crate::window;

const ID: &str = "main";

/// The menu entry that shows whether capturing is paused.
struct PauseItem(CheckMenuItem<Wry>);

pub fn create(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "열기", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "설정", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "수집 일시정지", true, false, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &settings, &pause, &line, &quit])?;

    app.manage(PauseItem(pause));

    let mut icon = TrayIconBuilder::with_id(ID)
        .tooltip("ClipRefine")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => window::open(app, None),
            "settings" => window::open_settings(app),
            "pause" => {
                toggle_pause(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::open(tray.app_handle(), None);
            }
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(app)?;
    Ok(())
}

/// Pauses capturing, or resumes it, and shows that everywhere. Returns whether it is paused now.
pub fn toggle_pause(app: &AppHandle) -> bool {
    let state = app.state::<Arc<AppState>>();
    let paused = !state.paused.fetch_xor(true, Ordering::Relaxed);
    // Only the display can fail from here on. Capturing already follows the new state.
    let _ = app.state::<PauseItem>().0.set_checked(paused);
    if let Some(icon) = app.tray_by_id(ID) {
        let text = if paused {
            "ClipRefine (일시정지)"
        } else {
            "ClipRefine"
        };
        let _ = icon.set_tooltip(Some(text));
    }
    let _ = app.emit("watcher:pause-changed", paused);
    paused
}
