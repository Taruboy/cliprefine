pub mod core;
pub mod dto;
pub mod state;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::Manager;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

use crate::core::storage::Storage;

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

fn open_storage() -> Result<Storage, Box<dyn std::error::Error>> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA 폴더를 찾을 수 없습니다.")?;
    let opened = Storage::open(&PathBuf::from(local).join("ClipRefine"))?;
    if let Some(dir) = opened.locked_dir {
        show_warning(&format!(
            "이전 기록을 열 수 없어 따로 보관하고 새로 시작했습니다.\n\n{}",
            dir.display()
        ));
    }
    Ok(opened.storage)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            match open_storage() {
                Ok(storage) => {
                    app.manage(Mutex::new(storage));
                }
                Err(e) => {
                    show_warning(&format!("클립보드 기록을 열 수 없어 종료합니다.\n\n{e}"));
                    std::process::exit(1);
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
