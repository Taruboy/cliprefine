//! Decides, before any content is read, whether a copy may be kept.

use std::sync::atomic::Ordering;

use crate::core::clipboard::{Clipboard, named_format};
use crate::state::AppState;

/// `apps` are the programs of the windows that may have made the copy, `None` when a program's name
/// cannot be found. One excluded program is enough to refuse.
pub fn allows_capture(state: &AppState, apps: &[Option<String>]) -> bool {
    if state.paused.load(Ordering::Relaxed) {
        return false;
    }
    let Ok(excluded) = state.storage().excluded_apps() else {
        return false;
    };
    if excluded.is_empty() {
        return true;
    }
    // SQLite's NOCASE only covers ASCII letters.
    let excluded: Vec<_> = excluded.iter().map(|app| app.to_lowercase()).collect();
    // An unknown program could be an excluded one.
    let is_allowed = |app: &Option<String>| {
        app.as_ref()
            .is_some_and(|app| !excluded.contains(&app.to_lowercase()))
    };
    !apps.is_empty() && apps.iter().all(is_allowed)
}

/// The file name in what someone entered: a name with or without `.exe`, or a whole path.
pub fn program_name(input: &str) -> Option<String> {
    let path = input.trim().trim_matches('"').trim();
    let name = path.rsplit(['\\', '/']).next()?;
    if name.is_empty() {
        None
    } else if name.to_lowercase().ends_with(".exe") {
        Some(name.into())
    } else {
        Some(format!("{name}.exe"))
    }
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

    fn app(name: &str) -> Option<String> {
        Some(name.to_string())
    }

    #[test]
    fn one_excluded_app_is_enough_to_refuse() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        let apps = ["KeePass.exe".to_string()];
        state.change_settings(state.settings(), &apps, 1).unwrap();
        assert!(allows_capture(&state, &[app("code.exe")]));
        for refused in [
            [app("code.exe"), app("keepass.exe")],
            [app("KEEPASS.EXE"), app("code.exe")],
        ] {
            assert!(!allows_capture(&state, &refused));
        }
        state.paused.store(true, Ordering::Relaxed);
        assert!(!allows_capture(&state, &[app("code.exe")]));
    }

    #[test]
    fn an_unknown_program_counts_as_excluded_once_there_is_a_list() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        assert!(allows_capture(&state, &[]) && allows_capture(&state, &[None]));
        let apps = ["KeePass.exe".to_string()];
        state.change_settings(state.settings(), &apps, 1).unwrap();
        assert!(!allows_capture(&state, &[app("code.exe"), None]));
        assert!(!allows_capture(&state, &[]));
    }

    #[test]
    fn program_names_are_taken_from_what_people_enter() {
        for (entered, name) in [
            ("KeePass", Some("KeePass.exe")),
            (" keepass.exe ", Some("keepass.exe")),
            (
                r#""C:\Program Files\KeePass\KeePass.exe""#,
                Some("KeePass.exe"),
            ),
            ("C:/a/b.EXE", Some("b.EXE")),
            ("", None),
            (r"C:\a\ ", None),
        ] {
            assert_eq!(program_name(entered).as_deref(), name, "{entered}");
        }
    }
}
