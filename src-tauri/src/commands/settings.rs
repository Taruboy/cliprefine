//! Commands for how the app behaves.

use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::commands::history::announce;
use crate::core::security::program_name;
use crate::dto::AppSettingsDto;
use crate::state::{AppState, now_ms};
use crate::{shortcut, tray, window};

/// Returns whether capturing is paused now.
#[tauri::command(async)]
pub fn toggle_pause(app: AppHandle) -> Result<bool, String> {
    Ok(tray::toggle_pause(&app))
}

#[tauri::command(async)]
pub fn get_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSettingsDto, String> {
    let excluded_apps = state.storage().excluded_apps().map_err(|e| e.to_string())?;
    Ok(AppSettingsDto {
        settings: state.settings(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        excluded_apps,
    })
}

/// Changes nothing when it fails, except that the last step has a message of its own.
#[tauri::command(async)]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettingsDto,
) -> Result<(), String> {
    let AppSettingsDto {
        settings,
        autostart,
        excluded_apps,
    } = settings;
    if !settings.is_valid() {
        return Err("설정 값이 올바르지 않습니다.".into());
    }
    let excluded_apps = program_names(&excluded_apps)?;

    // The old shortcut stays until the new one works. This also tries again after a start at
    // which another program had the shortcut.
    let previous = state.settings();
    shortcut::register(&app, &settings.shortcut)
        .map_err(|reason| format!("{reason} 다른 단축키를 골라 주세요."))?;
    let is_new_shortcut = settings.shortcut != previous.shortcut;
    if let Err(e) = state.change_settings(settings.clone(), &excluded_apps, now_ms()) {
        if is_new_shortcut {
            shortcut::unregister(&app, &settings.shortcut);
        }
        return Err(format!("설정을 저장하지 못했습니다. {e}"));
    }
    if is_new_shortcut {
        shortcut::unregister(&app, &previous.shortcut);
    }
    if let Err(e) = window::set_theme(&app, settings.theme) {
        eprintln!("the theme could not be applied: {e}");
    }
    announce(&app);

    let launcher = app.autolaunch();
    if launcher.is_enabled().ok() == Some(autostart) {
        return Ok(());
    }
    let changed = if autostart {
        launcher.enable()
    } else {
        launcher.disable()
    };
    changed.map_err(|e| format!("다른 설정은 저장했지만 자동 실행을 바꾸지 못했습니다. {e}"))
}

/// How many items these limits would remove right now.
#[tauri::command(async)]
pub fn count_expired(
    state: State<'_, Arc<AppState>>,
    max_items: u32,
    retention_days: u32,
) -> Result<u32, String> {
    state
        .storage()
        .count_expired(max_items, retention_days, now_ms())
        .map_err(|e| e.to_string())
}

/// Suggestions for the programs to exclude.
#[tauri::command(async)]
pub fn list_source_apps(state: State<'_, Arc<AppState>>) -> Result<Vec<String>, String> {
    state.storage().source_apps().map_err(|e| e.to_string())
}

/// An entry without a name is an error: leaving it out silently would look like it is excluded.
fn program_names(entries: &[String]) -> Result<Vec<String>, String> {
    let entries = entries.iter().filter(|entry| !entry.trim().is_empty());
    entries
        .map(|entry| {
            program_name(entry)
                .ok_or_else(|| format!("'{entry}'에서 프로그램 이름을 찾을 수 없습니다."))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_without_a_program_is_refused() {
        let entries =
            |list: &[&str]| program_names(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(entries(&["KeePass", " "]).unwrap(), ["KeePass.exe"]);
        assert_eq!(
            entries(&["a.exe", r"C:\a\"]).unwrap_err(),
            r"'C:\a\'에서 프로그램 이름을 찾을 수 없습니다."
        );
    }
}
