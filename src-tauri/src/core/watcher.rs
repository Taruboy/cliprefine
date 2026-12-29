//! Waits for clipboard changes on its own thread and saves them. It never polls.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, HWND_MESSAGE, MSG, PostThreadMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_CLIPBOARDUPDATE,
};
use windows::core::{PWSTR, Result, w};

use crate::core::capture::{self, Snapshot};
use crate::core::clipboard::{CF_DIB, CF_UNICODETEXT, Clipboard, OWN_ITEM, named_format};
use crate::core::{images, security};
use crate::state::{AppState, now_ms};

const WM_STOP: u32 = WM_APP;
/// Windows announces each change once, so giving up loses the copy. Only this thread waits.
const OPEN_PATIENCE: Duration = Duration::from_secs(2);

// Only a guard against copying huge blocks. `capture::save` applies the real limits, and blocks
// may be larger than their contents.
const MAX_TEXT_BLOCK: usize = 4 * 1024 * 1024;
const MAX_IMAGE_BLOCK: usize = 256 * 1024 * 1024;

/// Saves clipboard changes until it is dropped.
pub struct Watcher {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `on_saved` runs on the watcher's thread with the id of each saved item.
    pub fn start(state: Arc<AppState>, on_saved: impl Fn(i64) + Send + 'static) -> Result<Self> {
        let (ready, started) = mpsc::channel();
        let thread = thread::spawn(move || {
            let window = match Listener::new() {
                Ok(window) => window,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            // SAFETY: always succeeds.
            let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
            listen(&window, || {
                // Decoders and this code see data from any program, so one bad item must not
                // stop the thread. Messages never include clipboard contents.
                match catch_unwind(AssertUnwindSafe(|| save_current(&state, window.0))) {
                    Ok(Ok(Some(id))) => on_saved(id),
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => eprintln!("a clipboard item was not saved: {e}"),
                    Err(_) => eprintln!("a clipboard item could not be processed"),
                }
            });
        });
        let thread_id = started.recv().unwrap_or_else(|_| Err(E_FAIL.into()))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: no pointers are involved. The thread has a message queue, since it has a window.
        let stopping = unsafe { PostThreadMessageW(self.thread_id, WM_STOP, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take()
            && (stopping.is_ok() || thread.is_finished())
        {
            let _ = thread.join();
        }
    }
}

/// An invisible window that is told about every clipboard change.
struct Listener(HWND);

impl Listener {
    fn new() -> Result<Self> {
        // SAFETY: the class name is a static string, and the window stays on this thread.
        unsafe {
            let window = Self(CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )?);
            AddClipboardFormatListener(window.0)?;
            Ok(window)
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread and is destroyed only here.
        unsafe {
            let _ = RemoveClipboardFormatListener(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Clipboard changes arrive as posted messages, so the loop handles them without a window class.
fn listen(_window: &Listener, on_change: impl Fn()) {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing. Zero means quit and -1 means failure.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_STOP => break,
            WM_CLIPBOARDUPDATE => on_change(),
            // SAFETY: the message came from GetMessageW.
            _ => unsafe {
                DispatchMessageW(&message);
            },
        }
    }
}

fn save_current(
    state: &AppState,
    window: HWND,
) -> std::result::Result<Option<i64>, crate::core::storage::StorageError> {
    let Some(copied) = read(state, window) else {
        return Ok(None);
    };
    // The clipboard is closed again by now, so other programs do not wait for the slow part.
    let image = match copied.image {
        Some(RawImage::Png(data)) => images::decode_png(&data),
        Some(RawImage::Dib(data)) => images::decode_dib(&data),
        None => None,
    };
    let snapshot = Snapshot {
        text: copied.text,
        html: copied.html,
        image,
        source_exe: copied.source_exe,
    };
    capture::save(state, snapshot, now_ms())
}

struct Copied {
    text: Option<String>,
    html: Option<String>,
    image: Option<RawImage>,
    source_exe: Option<String>,
}

enum RawImage {
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

/// Returns `None` when the copy may not be kept or cannot be read.
fn read(state: &AppState, window: HWND) -> Option<Copied> {
    let Some(clipboard) = Clipboard::open(window, OPEN_PATIENCE) else {
        eprintln!("another program kept the clipboard, so a copy was not saved");
        return None;
    };
    if clipboard.has(named_format(OWN_ITEM)) {
        return None;
    }
    // The active program is usually, but not always, the one that owns the clipboard.
    // SAFETY: no pointers are involved.
    let windows = unsafe { [GetClipboardOwner().ok(), Some(GetForegroundWindow())] };
    let windows = windows.into_iter().flatten();
    let apps: Vec<_> = windows
        .filter(|window| !window.is_invalid())
        .map(exe_name)
        .collect();
    if !security::allows_capture(state, &apps) || security::is_marked_private(&clipboard) {
        return None;
    }

    let text = if clipboard.has(CF_UNICODETEXT) {
        // Text that is too large ends here, instead of being kept as a picture of itself.
        Some(utf16_text(&clipboard.read(CF_UNICODETEXT, MAX_TEXT_BLOCK)?))
    } else {
        None
    };
    let is_blank = text.as_deref().is_none_or(|text| text.trim().is_empty());
    let (mut html, mut image) = (None, None);
    if is_blank {
        let png = named_format("PNG");
        image = if clipboard.has(png) {
            clipboard.read(png, MAX_IMAGE_BLOCK).map(RawImage::Png)
        } else {
            clipboard.read(CF_DIB, MAX_IMAGE_BLOCK).map(RawImage::Dib)
        };
    } else {
        html = clipboard
            .read(named_format("HTML Format"), MAX_TEXT_BLOCK)
            .map(|data| utf8_text(&data));
    }
    Some(Copied {
        text,
        html,
        image,
        source_exe: apps.into_iter().flatten().next(),
    })
}

fn utf16_text(data: &[u8]) -> String {
    let units: Vec<u16> = data
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn utf8_text(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).into_owned()
}

/// The file name of the program that owns a window, such as `notepad.exe`.
fn exe_name(window: HWND) -> Option<String> {
    let mut path = [0_u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the buffer and its length match, and the process handle is closed once.
    unsafe {
        let mut process_id = 0;
        GetWindowThreadProcessId(window, Some(&mut process_id));
        if process_id == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let buffer = PWSTR(path.as_mut_ptr());
        let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer, &mut length);
        let _ = CloseHandle(process);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    path.rsplit('\\').next().map(str::to_owned)
}
