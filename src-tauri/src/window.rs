//! The popup: where it appears, and which window gets the focus back.

use std::sync::{Mutex, PoisonError};

use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalRect, WebviewWindow, Window,
    WindowEvent,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, SetForegroundWindow,
};

const LABEL: &str = "main";
// The same size as in tauri.conf.json.
const WIDTH: f64 = 680.0;
const HEIGHT: f64 = 460.0;

/// The window that was active before the popup opened, if it is known.
/// A number, because window handles cannot move between threads.
#[derive(Default)]
pub struct Popup {
    target: Mutex<Option<isize>>,
    /// Held while an item is being pasted, so that a second press cannot paste it twice.
    pub pasting: Mutex<()>,
}

impl Popup {
    pub fn target(&self) -> Option<HWND> {
        let target = self.target.lock().unwrap_or_else(PoisonError::into_inner);
        target.map(|window| HWND(window as _))
    }

    fn set_target(&self, window: Option<HWND>) {
        let mut target = self.target.lock().unwrap_or_else(PoisonError::into_inner);
        *target = window.map(|window| window.0 as isize);
    }
}

pub fn find(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// Opens the popup over the active window, or closes it again.
pub fn toggle(app: &AppHandle) {
    let is_open = find(app).is_some_and(|window| window.is_visible().unwrap_or(false));
    if is_open {
        dismiss(app);
        return;
    }
    // SAFETY: no pointers are involved.
    let active = unsafe { GetForegroundWindow() };
    open(app, (!active.is_invalid()).then_some(active));
}

/// Without a `target`, chosen items are only copied.
pub fn open(app: &AppHandle, target: Option<HWND>) {
    app.state::<Popup>().set_target(target);
    if let Err(e) = show(app, target) {
        eprintln!("the popup could not be opened: {e}");
    }
}

fn show(app: &AppHandle, target: Option<HWND>) -> tauri::Result<()> {
    let window = find(app).ok_or(tauri::Error::WindowNotFound)?;
    if let Some(monitor) = monitor(&window, target)? {
        window.set_position(position(monitor.work_area(), monitor.scale_factor()))?;
    }
    window.show()?;
    window.set_focus()?;
    window.emit("popup:shown", ())
}

/// Hides the popup and returns to the window that was active before.
pub fn dismiss(app: &AppHandle) {
    if let Some(target) = app.state::<Popup>().target() {
        // SAFETY: no pointers are involved, and a closed window only makes the call fail.
        let _ = unsafe { SetForegroundWindow(target) };
    }
    hide(app);
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = find(app) {
        // Fails only while the app is closing.
        let _ = window.hide();
    }
}

/// The app lives in the tray, so its window is only ever hidden.
pub fn on_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::Focused(false) => hide(window.app_handle()),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            dismiss(window.app_handle());
        }
        _ => {}
    }
}

/// The screen the user is working on.
fn monitor(window: &WebviewWindow, target: Option<HWND>) -> tauri::Result<Option<Monitor>> {
    let (x, y) = match target.and_then(center) {
        Some(point) => point,
        None => window.cursor_position()?.into(),
    };
    match window.monitor_from_point(x, y)? {
        Some(monitor) => Ok(Some(monitor)),
        None => window.primary_monitor(),
    }
}

fn center(window: HWND) -> Option<(f64, f64)> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is valid for writing, and a closed window only makes the call fail.
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    let middle = |a: i32, b: i32| (f64::from(a) + f64::from(b)) / 2.0;
    Some((middle(rect.left, rect.right), middle(rect.top, rect.bottom)))
}

/// Centered, with its top at 23% of the height, or higher when it would not fit below that.
fn position(area: &PhysicalRect<i32, u32>, scale: f64) -> PhysicalPosition<i32> {
    let (left, top) = (area.position.x, area.position.y);
    let (width, height) = (area.size.width as i32, area.size.height as i32);
    let x = left + (width - (WIDTH * scale) as i32) / 2;
    let lowest = top + height - (HEIGHT * scale) as i32;
    PhysicalPosition::new(x, (top + height * 23 / 100).min(lowest).max(top))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::PhysicalSize;

    #[test]
    fn the_popup_fits_on_every_screen() {
        for (x, y, width, height, scale, expected) in [
            (0, 0, 1920, 1032, 1.0, (620, 237)),
            (-2560, 0, 2560, 1400, 1.5, (-1790, 322)),
            (0, 0, 1366, 728, 1.25, (258, 153)),
            (0, 40, 800, 400, 1.0, (60, 40)),
        ] {
            let area = PhysicalRect {
                position: PhysicalPosition::new(x, y),
                size: PhysicalSize::new(width, height),
            };
            let found = position(&area, scale);
            assert_eq!((found.x, found.y), expected);
        }
    }
}
