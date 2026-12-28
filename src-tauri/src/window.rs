//! The popup: where it appears, and which window gets the focus back.

use std::sync::{Mutex, MutexGuard, PoisonError};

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

/// What the popup was opened for. Closing it ends the session, and with it a paste that has
/// not reached the other window yet.
#[derive(Default)]
struct Session {
    number: u64,
    /// The window that was active before, if it is known. A number, because window handles
    /// cannot move between threads.
    target: Option<isize>,
}

#[derive(Default)]
pub struct Popup {
    session: Mutex<Session>,
    /// Held while an item is being pasted, so that a second press cannot paste it twice.
    pub pasting: Mutex<()>,
}

impl Popup {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number of the current session, and its target.
    pub fn current(&self) -> (u64, Option<HWND>) {
        let session = self.session();
        (
            session.number,
            session.target.map(|window| HWND(window as _)),
        )
    }

    pub fn is_current(&self, number: u64) -> bool {
        self.session().number == number
    }

    /// Also ends the previous session, and returns its target.
    fn start(&self, target: Option<HWND>) -> Option<HWND> {
        let mut session = self.session();
        session.number += 1;
        let previous = session.target.take();
        session.target = target.map(|window| window.0 as isize);
        previous.map(|window| HWND(window as _))
    }

    fn end(&self) -> Option<HWND> {
        self.start(None)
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
    app.state::<Popup>().start(target);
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
    // Ends the session first: a paste in progress must not find its target active again.
    if let Some(target) = app.state::<Popup>().end() {
        // SAFETY: no pointers are involved, and a closed window only makes the call fail.
        let _ = unsafe { SetForegroundWindow(target) };
    }
    hide(app);
}

pub fn hide(app: &AppHandle) {
    app.state::<Popup>().end();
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
    fn closing_or_reopening_the_popup_ends_its_session() {
        let popup = Popup::default();
        let window = HWND(7 as _);
        popup.start(Some(window));
        let (first, target) = popup.current();
        assert!(target == Some(window) && popup.is_current(first));
        assert!(popup.end() == Some(window));
        assert!(!popup.is_current(first) && popup.current().1.is_none());
        popup.start(Some(window));
        assert!(!popup.is_current(first));
    }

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
