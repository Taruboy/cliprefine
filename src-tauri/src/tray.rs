//! The icon that keeps the app reachable while its window is hidden.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle};

use crate::state::AppState;
use crate::window;

const ID: &str = "main";

pub fn create(app: &App, state: Arc<AppState>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "열기", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "수집 일시정지", true, false, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &line, &quit])?;

    let mut icon = TrayIconBuilder::with_id(ID)
        .tooltip("ClipRefine")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => window::open(app, None),
            "pause" => {
                let paused = !state.paused.fetch_xor(true, Ordering::Relaxed);
                show_pause(app, &pause, paused);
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

fn show_pause(app: &AppHandle, item: &CheckMenuItem<tauri::Wry>, paused: bool) {
    // Only the display can fail here. Capturing already follows the new state.
    let _ = item.set_checked(paused);
    if let Some(icon) = app.tray_by_id(ID) {
        let text = if paused {
            "ClipRefine (일시정지)"
        } else {
            "ClipRefine"
        };
        let _ = icon.set_tooltip(Some(text));
    }
}
