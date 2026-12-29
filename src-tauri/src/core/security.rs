//! Decides, before any content is read, whether a copy may be kept.

use std::sync::atomic::Ordering;

use crate::core::clipboard::{Clipboard, named_format};
use crate::state::AppState;

/// `apps` are the programs that may have made the copy. One excluded program is enough to refuse.
pub fn allows_capture(state: &AppState, apps: &[Option<String>]) -> bool {
    if state.paused.load(Ordering::Relaxed) {
        return false;
    }
    let storage = state.storage();
    // An unreadable list counts as excluded.
    apps.iter()
        .flatten()
        .all(|app| matches!(storage.is_excluded(app), Ok(false)))
}

/// Password managers mark their copies with these formats.
pub fn is_marked_private(clipboard: &Clipboard) -> bool {
    let has = |name| clipboard.has(named_format(name));
    if has("ExcludeClipboardContentFromMonitorProcessing") || has("Clipboard Viewer Ignore") {
        return true;
    }
    let history = named_format("CanIncludeInClipboardHistory");
    clipboard.has(history)
        && clipboard
            .read(history, 1024)
            .and_then(|data| data.first_chunk().copied())
            .is_none_or(|allowed| u32::from_le_bytes(allowed) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_excluded_app_is_enough_to_refuse() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        let app = |name: &str| Some(name.to_string());
        let apps = ["KeePass.exe".to_string()];
        let settings = state.settings();
        state.change_settings(settings, &apps, 1).unwrap();
        assert!(allows_capture(&state, &[app("code.exe"), None]));
        assert!(allows_capture(&state, &[None, None]));
        assert!(!allows_capture(
            &state,
            &[app("code.exe"), app("keepass.exe")]
        ));
        assert!(!allows_capture(
            &state,
            &[app("KEEPASS.EXE"), app("code.exe")]
        ));
        state.paused.store(true, Ordering::Relaxed);
        assert!(!allows_capture(&state, &[app("code.exe"), None]));
    }
}
