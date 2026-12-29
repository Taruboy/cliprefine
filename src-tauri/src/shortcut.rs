//! The keys that open the popup from anywhere.

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::window;

/// Accepts only what the settings screen offers. Digits are left out, since the popup uses
/// Alt with a digit itself.
pub fn parse(text: &str) -> Option<Shortcut> {
    let (modifiers, key) = text.rsplit_once('+')?;
    let is_offered = ["Alt", "Ctrl+Alt", "Ctrl+Shift"].contains(&modifiers)
        && matches!(key.as_bytes(), [b'A'..=b'Z']);
    is_offered.then(|| text.parse().ok())?
}

/// Does nothing when the shortcut already opens the popup. Waits for the main thread.
pub fn register(app: &AppHandle, text: &str) -> Result<(), String> {
    let shortcut = parse(text).ok_or("알 수 없는 단축키입니다.")?;
    let shortcuts = app.global_shortcut();
    if shortcuts.is_registered(shortcut) {
        return Ok(());
    }
    shortcuts
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                window::toggle(app);
            }
        })
        .map_err(|_| format!("다른 프로그램이 {text} 단축키를 쓰고 있습니다."))
}

pub fn unregister(app: &AppHandle, text: &str) {
    if let Some(shortcut) = parse(text)
        && app.global_shortcut().is_registered(shortcut)
        && let Err(e) = app.global_shortcut().unregister(shortcut)
    {
        eprintln!("a shortcut could not be released: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_offered_shortcuts_are_accepted() {
        for text in ["Alt+V", "Ctrl+Alt+Z", "Ctrl+Shift+A"] {
            assert!(parse(text).is_some(), "{text}");
        }
        for text in [
            "V",
            "Ctrl+C",
            "Alt+3",
            "Alt+Shift+V",
            "Super+V",
            "Alt+F4",
            "Alt+",
            "Alt+v",
            "",
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
    }
}
