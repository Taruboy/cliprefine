//! Runs the real watcher against a clipboard of its own.
//!
//! The clipboard belongs to a window station, so moving this process to a new one keeps the user's
//! clipboard out of reach. Child processes would start on the user's station: never spawn any.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use cliprefine_lib::core::clipboard::{Clipboard, OWN_ITEM, named_format};
use cliprefine_lib::core::paster;
use cliprefine_lib::core::watcher::Watcher;
use cliprefine_lib::dto::{ContentType, Filter};
use cliprefine_lib::state::{AppState, now_ms};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation,
    GetUserObjectInformationW, SetProcessWindowStation, SetThreadDesktop, UOI_NAME,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW,
    WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{HSTRING, PCWSTR, w};

type Format = (u32, Vec<u8>);

struct Isolated {
    writes: mpsc::Sender<(Vec<Format>, Duration)>,
    done: mpsc::Receiver<()>,
}

impl Isolated {
    fn new() -> Self {
        // SAFETY: plain calls with valid arguments. The handles stay open until the process ends.
        unsafe {
            let station = CreateWindowStationW(PCWSTR::null(), 0, 0x37F, None).unwrap();
            SetProcessWindowStation(station).unwrap();
            let all_access = 0x1000_0000;
            let flags = DESKTOP_CONTROL_FLAGS(0);
            let desktop = CreateDesktopW(
                w!("isolated"),
                PCWSTR::null(),
                None,
                flags,
                all_access,
                None,
            );
            SetThreadDesktop(desktop.unwrap()).unwrap();
        }
        let (writes, jobs) = mpsc::channel::<(Vec<Format>, Duration)>();
        let (finished, done) = mpsc::channel();
        thread::spawn(move || {
            // SAFETY: the window is created, used and destroyed on this thread.
            unsafe {
                let owner = message_window();
                loop {
                    match jobs.recv_timeout(Duration::from_millis(5)) {
                        Ok((formats, hold)) => {
                            write(owner, formats);
                            if !hold.is_zero() {
                                open(owner);
                                thread::sleep(hold);
                                CloseClipboard().unwrap();
                            }
                            finished.send(()).unwrap();
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    // Whoever copies next waits for the previous owner to answer.
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                }
                let _ = DestroyWindow(owner);
            }
        });
        Self { writes, done }
    }

    fn put(&self, formats: &[Format]) {
        self.put_and_hold(formats, Duration::ZERO);
    }

    fn put_and_hold(&self, formats: &[Format], hold: Duration) {
        self.writes.send((formats.to_vec(), hold)).unwrap();
        self.done.recv().unwrap();
    }
}

fn station_name() -> String {
    let mut name = [0_u16; 128];
    // SAFETY: the buffer is 256 bytes long, as stated.
    unsafe {
        let station = HANDLE(GetProcessWindowStation().unwrap().0);
        let buffer = Some(name.as_mut_ptr().cast());
        GetUserObjectInformationW(station, UOI_NAME, buffer, 256, None).unwrap();
    }
    let text = String::from_utf16_lossy(&name);
    text.trim_end_matches('\0').to_string()
}

fn message_window() -> HWND {
    let (style, extended) = (WINDOW_STYLE(0), WINDOW_EX_STYLE(0));
    let class = w!("STATIC");
    // SAFETY: the class name is a static string.
    unsafe {
        CreateWindowExW(
            extended,
            class,
            None,
            style,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

/// The watcher may be reading the previous contents.
fn open(owner: HWND) {
    for _ in 0..100 {
        // SAFETY: the window belongs to this thread.
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("the clipboard stayed busy");
}

fn write(owner: HWND, formats: Vec<Format>) {
    assert_ne!(station_name(), "WinSta0", "this is the user's clipboard");
    open(owner);
    // SAFETY: the clipboard is open, and it takes over each filled memory block.
    unsafe {
        EmptyClipboard().unwrap();
        for (format, data) in formats {
            let memory = GlobalAlloc(GMEM_MOVEABLE, data.len()).unwrap();
            let target = GlobalLock(memory).cast::<u8>();
            std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(format, HANDLE(memory.0)).unwrap();
        }
        CloseClipboard().unwrap();
    }
}

fn text(text: &str) -> Format {
    let units = text.encode_utf16().chain([0]);
    (13, units.flat_map(u16::to_le_bytes).collect())
}

fn custom(name: &str, data: &[u8]) -> Format {
    // SAFETY: the name outlives the call.
    let id = unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) };
    (id, data.to_vec())
}

fn html(fragment: &str) -> Format {
    let body = format!("Version:0.9\r\n<!--StartFragment-->{fragment}<!--EndFragment-->\0");
    custom("HTML Format", body.as_bytes())
}

fn dib(width: i32, height: i32) -> Format {
    let mut data = Vec::new();
    data.extend(40_u32.to_le_bytes());
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    data.extend(1_u16.to_le_bytes());
    data.extend(32_u16.to_le_bytes());
    data.extend([0; 24]);
    data.extend([0, 0, 255, 0].repeat((width * height) as usize));
    (8, data)
}

fn broken_dib() -> Format {
    let (format, mut data) = dib(4, 3);
    data.truncate(45);
    (format, data)
}

#[test]
fn watches_an_isolated_clipboard() {
    let clipboard = Isolated::new();
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::open(dir.path(), now_ms()).unwrap().0);
    let (tx, rx) = mpsc::channel();
    let watcher = Watcher::start(state.clone(), move |id| tx.send(id).unwrap()).unwrap();
    let saved = || {
        rx.recv_timeout(Duration::from_secs(3))
            .expect("not captured")
    };
    let ignored = || {
        rx.recv_timeout(Duration::from_millis(400))
            .expect_err("captured");
    };
    let item = |id| state.storage().get(id).unwrap().unwrap().item;
    let me = std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    clipboard.put(&[text("https://example.com")]);
    let url = item(saved());
    assert!(url.content_type == ContentType::Url);
    assert_eq!(url.source_app_exe, Some(me.clone()));

    clipboard.put(&[text("굵게"), html("<b>굵게</b>")]);
    let rich = item(saved());
    assert!(rich.content_type == ContentType::RichText);
    assert!(rich.html_text.unwrap().contains("<b>굵게</b>"));

    clipboard.put(&[dib(4, 3)]);
    assert!(item(saved()).content_type == ContentType::Image);
    clipboard.put(&[broken_dib()]);
    ignored();

    for marker in [
        "ExcludeClipboardContentFromMonitorProcessing",
        "Clipboard Viewer Ignore",
    ] {
        clipboard.put(&[text("비밀"), custom(marker, &[0])]);
        ignored();
    }
    clipboard.put(&[
        text("비밀"),
        custom("CanIncludeInClipboardHistory", &0u32.to_le_bytes()),
    ]);
    ignored();
    clipboard.put(&[
        text("허용"),
        custom("CanIncludeInClipboardHistory", &1u32.to_le_bytes()),
    ]);
    saved();

    let settings = state.settings();
    let excluded = [me.to_uppercase()];
    state
        .change_settings(settings.clone(), &excluded, now_ms())
        .unwrap();
    clipboard.put(&[text("제외 앱")]);
    ignored();
    state.change_settings(settings, &[], now_ms()).unwrap();

    state.paused.store(true, Ordering::Relaxed);
    clipboard.put(&[text("일시정지")]);
    ignored();
    state.paused.store(false, Ordering::Relaxed);

    // Another program may keep the clipboard for a while, for example to read a large image.
    clipboard.put_and_hold(&[text("잠깐 잡힘")], Duration::from_millis(700));
    saved();

    assert_eq!(
        state
            .storage()
            .query("비밀", Filter::All, 9, 0)
            .unwrap()
            .len(),
        0
    );
    // What ClipRefine writes itself is not a new copy.
    assert_ne!(station_name(), "WinSta0", "this is the user's clipboard");
    let window = message_window();
    let own = named_format(OWN_ITEM);
    let board = Clipboard::open(window, Duration::from_secs(1)).unwrap();
    board.replace(&[(own, vec![1]), text("직접 씀")]).unwrap();
    assert_eq!(board.read(own, 16).unwrap()[0], 1);
    drop(board);
    // No window is active here, so nothing may be typed.
    assert!(!paster::paste_into(window) && !paster::focus(window, || true));
    // The next program to copy would otherwise wait for this window to answer.
    // SAFETY: the window belongs to this thread.
    unsafe { DestroyWindow(window) }.unwrap();
    ignored();
    // The same text copied by a program is.
    clipboard.put(&[text("직접 씀")]);
    saved();

    drop(watcher);
    clipboard.put(&[text("종료 후")]);
    ignored();
}
