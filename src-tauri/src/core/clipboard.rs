//! Thin, safe access to the Windows clipboard.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::core::HSTRING;

const OPEN_RETRY: Duration = Duration::from_millis(20);

/// The open clipboard. Other programs cannot change it until this is dropped.
pub struct Clipboard(());

impl Clipboard {
    /// Keeps trying for `patience`, because other programs often hold the clipboard after a copy.
    pub fn open(window: HWND, patience: Duration) -> Option<Self> {
        let start = Instant::now();
        loop {
            // SAFETY: no pointers are involved, and an invalid window only makes the call fail.
            if unsafe { OpenClipboard(window) }.is_ok() {
                return Some(Self(()));
            }
            if start.elapsed() >= patience {
                return None;
            }
            sleep(OPEN_RETRY);
        }
    }

    pub fn has(&self, format: u32) -> bool {
        // SAFETY: no pointers are involved.
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }

    /// Returns `None` when the format is missing, unreadable, empty or larger than `max_bytes`.
    pub fn read(&self, format: u32, max_bytes: usize) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open, so the memory stays valid until `self` is dropped, and it
        // is locked while exactly its own size is copied.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(memory);
            if size == 0 || size > max_bytes {
                return None;
            }
            let data = GlobalLock(memory).cast::<u8>();
            if data.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(data, size).to_vec();
            // Reports an "error" when the lock count reaches zero, which is the normal case.
            let _ = GlobalUnlock(memory);
            Some(copy)
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this value only exists while this thread has the clipboard open.
        let _ = unsafe { CloseClipboard() };
    }
}

/// The id of a format that programs know by name.
pub fn named_format(name: &str) -> u32 {
    // SAFETY: the string outlives the call.
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}
