//! The popup: where it appears, and which window gets the focus back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalRect, PhysicalSize, Webview,
    WebviewWindow, Window, WindowEvent,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, IsChild,
    SetForegroundWindow,
};

use crate::dto::Theme;

const LABEL: &str = "main";
// The same size as in tauri.conf.json.
const WIDTH: f64 = 680.0;
const HEIGHT: f64 = 460.0;
/// Only the list, without the preview beside it.
const COMPACT_WIDTH: f64 = 380.0;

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
    pub compact: AtomicBool,
    /// Whether the popup stays when another window is chosen, as the settings do.
    keeps_open: AtomicBool,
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

    fn width(&self) -> f64 {
        if self.compact.load(Ordering::Relaxed) {
            COMPACT_WIDTH
        } else {
            WIDTH
        }
    }

    pub fn is_current(&self, number: u64) -> bool {
        self.session().number == number
    }

    /// Lasts until the session ends.
    pub fn keep_open(&self, keep: bool) {
        self.keeps_open.store(keep, Ordering::Relaxed);
    }

    fn stays_open(&self) -> bool {
        self.keeps_open.load(Ordering::Relaxed)
    }

    /// Also ends the previous session, and returns its target.
    fn start(&self, target: Option<HWND>) -> Option<HWND> {
        self.keep_open(false);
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

/// Whether the popup is the window that receives the keys.
fn is_active(app: &AppHandle) -> bool {
    // SAFETY: no pointers are involved.
    let active = unsafe { GetForegroundWindow() };
    find(app).is_some_and(|window| {
        window.is_visible().unwrap_or(false) && window.hwnd().is_ok_and(|own| own.0 == active.0)
    })
}

/// Whether the keys go to a window inside `window`, such as the page, and not to `window` itself.
fn is_focus_inside(window: HWND) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` has its size set, and 0 stands for the thread of the active window.
    unsafe { GetGUIThreadInfo(0, &mut info).is_ok() && IsChild(window, info.hwndFocus).as_bool() }
}

/// Opens the popup over the active window, or closes it again. A popup that is visible behind
/// the user's work opens again for the window in front.
pub fn toggle(app: &AppHandle) {
    if is_active(app) {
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

/// The page replaces the list with the settings.
pub fn open_settings(app: &AppHandle) {
    open(app, None);
    // Fails only while the app is closing.
    let _ = app.emit("settings:shown", ());
}

fn show(app: &AppHandle, target: Option<HWND>) -> tauri::Result<()> {
    let window = find(app).ok_or(tauri::Error::WindowNotFound)?;
    let monitor = monitor(&window, target)?;
    if let Some(monitor) = &monitor {
        place(app, &window, monitor)?;
    }
    window.show()?;
    // Windows may report the scale of another screen only now, and the window then grows or shrinks
    // by it although it already has the right size.
    if let Some(monitor) = &monitor {
        place(app, &window, monitor)?;
    }
    window.set_focus()?;
    window.emit("popup:shown", ())
}

/// Also changes `prefers-color-scheme` for the page.
pub fn set_theme(app: &AppHandle, theme: Theme) -> tauri::Result<()> {
    let window = find(app).ok_or(tauri::Error::WindowNotFound)?;
    window.set_theme(match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    })
}

/// Folds the preview away, or shows it again.
pub fn set_compact(app: &AppHandle, compact: bool) -> tauri::Result<()> {
    app.state::<Popup>()
        .compact
        .store(compact, Ordering::Relaxed);
    let window = find(app).ok_or(tauri::Error::WindowNotFound)?;
    match window.current_monitor()? {
        Some(monitor) => place(app, &window, &monitor),
        // The next `show` finds the right place.
        None => Ok(()),
    }
}

/// Moves first: Windows changes the size on the way to a screen with another scale.
fn place(app: &AppHandle, window: &WebviewWindow, monitor: &Monitor) -> tauri::Result<()> {
    let width = app.state::<Popup>().width();
    let bounds = bounds(monitor.work_area(), monitor.scale_factor(), width);
    window.set_position(bounds.position)?;
    window.set_size(bounds.size)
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
        // Both fail only while the app is closing.
        let _ = window.hide();
        // The page must not keep what it showed, or the next opening would start with it.
        let _ = window.emit("popup:hidden", ());
    }
}

/// The app lives in the tray, so its window is only ever hidden.
pub fn on_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::Focused(false) => match find(window.app_handle()) {
            // An event from before the popup was opened again, or the focus only left the page.
            // With the focus back on the page, leaving the popup is noticed later. A page that has
            // the focus must not get it again: that sends this same event, over and over.
            Some(popup) if is_active(window.app_handle()) => {
                if !popup.hwnd().is_ok_and(|own| is_focus_inside(HWND(own.0))) {
                    let page: &Webview = popup.as_ref();
                    let _ = page.set_focus();
                }
            }
            _ if window.state::<Popup>().stays_open() => {}
            _ => hide(window.app_handle()),
        },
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
/// Never larger than the screen's free area.
fn bounds(area: &PhysicalRect<i32, u32>, scale: f64, width: f64) -> PhysicalRect<i32, u32> {
    let free = area.size;
    let size = PhysicalSize::new(
        ((width * scale) as u32).min(free.width),
        ((HEIGHT * scale) as u32).min(free.height),
    );
    let left = (free.width - size.width) / 2;
    let top = (free.height * 23 / 100).min(free.height - size.height);
    PhysicalRect {
        position: PhysicalPosition::new(
            area.position.x + left as i32,
            area.position.y + top as i32,
        ),
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_new_session_does_not_stay_open() {
        let popup = Popup::default();
        popup.start(None);
        popup.keep_open(true);
        assert!(popup.stays_open());
        popup.start(None);
        assert!(!popup.stays_open());
        popup.keep_open(true);
        popup.end();
        assert!(!popup.stays_open());
    }

    #[test]
    fn the_popup_fits_on_every_screen() {
        let area = |x, y, width, height| PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(width, height),
        };
        let full_hd = area(0, 0, 1920, 1032);
        for (area, scale, width, expected) in [
            (full_hd, 1.0, 680.0, (620, 237, 680, 460)),
            (
                area(-2560, 0, 2560, 1400),
                1.5,
                680.0,
                (-1790, 322, 1020, 690),
            ),
            (area(0, 0, 1366, 728), 1.25, 680.0, (258, 153, 850, 575)),
            (area(0, 40, 800, 400), 1.0, 680.0, (60, 40, 680, 400)),
            (area(0, 0, 1080, 1872), 1.75, 680.0, (0, 430, 1080, 805)),
            (full_hd, 1.0, 380.0, (770, 237, 380, 460)),
        ] {
            let PhysicalRect { position, size } = bounds(&area, scale, width);
            let found = (position.x, position.y, size.width, size.height);
            assert_eq!(found, expected);
        }
    }
}
