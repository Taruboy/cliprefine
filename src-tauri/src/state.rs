//! What the commands and the clipboard watcher share.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::images::ImageStore;
use crate::core::storage::{SETTINGS, Storage, StorageError};
use crate::dto::Settings;

/// The key for whether the preview is folded away.
pub const COMPACT: &str = "compact";
/// The key of where the user moved the popup.
pub const SPOT: &str = "spot";

pub struct AppState {
    storage: Mutex<Storage>,
    /// The same as in the storage. Locked only for a moment, also while the storage is locked.
    settings: Mutex<Settings>,
    pub images: ImageStore,
    pub paused: AtomicBool,
}

impl AppState {
    /// Also returns where an unreadable history was moved, if there was one.
    pub fn open(dir: &Path, now: i64) -> Result<(Self, Option<PathBuf>), StorageError> {
        let opened = Storage::open(dir)?;
        // Read before anything is removed: the usual limits could be lower than the chosen ones.
        let settings = match opened.storage.value(SETTINGS)? {
            Some(settings) if Settings::is_valid(&settings) => settings,
            // The chosen limits are unknown, so nothing is removed that could have been kept.
            _ if opened.storage.has_value(SETTINGS)? => Settings::keeping_the_most(),
            _ => Settings::default(),
        };
        let state = Self {
            storage: Mutex::new(opened.storage),
            settings: Mutex::new(settings),
            images: ImageStore::new(dir),
            paused: AtomicBool::new(false),
        };
        {
            let mut storage = state.storage();
            state.prune(&storage, now)?;
            // The old descriptions still work, and the next start tries again.
            if let Err(e) = storage.refresh_derived(now) {
                eprintln!("older items were not described again: {e}");
            }
            // A file that cannot be removed now is found again at the next start.
            let _ = state.images.sweep(&storage.image_files()?);
        }
        Ok((state, opened.locked_dir))
    }

    /// Every write is one SQLite statement or transaction, so a panic cannot leave it half done.
    pub fn storage(&self) -> MutexGuard<'_, Storage> {
        self.storage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn settings(&self) -> Settings {
        let settings = self.settings.lock();
        settings.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Saves everything or nothing, and then removes what is past the new limits.
    pub fn change_settings(
        &self,
        settings: Settings,
        excluded_apps: &[String],
        now: i64,
    ) -> Result<(), StorageError> {
        let mut storage = self.storage();
        storage.save_settings(&settings, excluded_apps, now)?;
        *self.settings.lock().unwrap_or_else(PoisonError::into_inner) = settings;
        // The settings are saved, and the next copy tries this again.
        if let Err(e) = self.prune(&storage, now) {
            eprintln!("old items were not removed: {e}");
        }
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<(), StorageError> {
        let storage = self.storage();
        let files = storage.delete(id)?;
        self.remove_files(&storage, &files);
        Ok(())
    }

    /// Removes everything except pinned items.
    pub fn clear(&self) -> Result<(), StorageError> {
        let storage = self.storage();
        let files = storage.clear_unpinned()?;
        self.remove_files(&storage, &files);
        Ok(())
    }

    /// Takes the locked history, so that the same image cannot be saved again in between.
    fn remove_files(&self, _storage: &Storage, files: &[String]) {
        // The sweep at the next start removes whatever is left.
        let _ = self.images.remove(files);
    }

    /// Returns the PNG for a path of `images::address`. Only items can be asked for, never files.
    pub fn image(&self, path: &str) -> Option<Vec<u8>> {
        let (size, id) = path.strip_prefix('/')?.split_once('/')?;
        // Released before the file is decrypted, which can take a while.
        let stored = self.storage().get(id.parse().ok()?).ok()??;
        let file = match size {
            "full" => stored.item.image_path,
            "thumb" => stored.item.thumb_path,
            _ => None,
        };
        self.images.load(&file?).ok()
    }

    /// Removes items past the retention limits, with their image files.
    pub fn prune(&self, storage: &Storage, now: i64) -> Result<(), StorageError> {
        let limits = self.settings();
        let files = storage.gc(limits.max_items, limits.retention_days, now)?;
        self.remove_files(storage, &files);
        Ok(())
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capture::{Snapshot, save};
    use crate::core::images;
    use crate::dto::{Filter, Theme};
    use image::{Rgba, RgbaImage};

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        (dir, state)
    }

    #[test]
    fn a_deleted_item_takes_its_image_files_along() {
        let (_d, state) = state();
        let picture = RgbaImage::from_pixel(300, 20, Rgba([255, 0, 0, 255]));
        let encoded = images::encode(&picture, usize::MAX).unwrap().unwrap();
        let snapshot = Snapshot {
            image: Some(picture),
            ..Default::default()
        };
        let id = save(&state, snapshot, 1).unwrap().unwrap();
        let files = [encoded.image_file(), encoded.thumb_file()];
        assert!(files.iter().all(|file| state.images.load(file).is_ok()));

        state.delete(id).unwrap();
        assert!(state.storage().get(id).unwrap().is_none());
        assert!(files.iter().all(|file| state.images.load(file).is_err()));
        state.delete(id).unwrap();
    }

    #[test]
    fn images_are_served_by_item_id_only() {
        let (_d, state) = state();
        let picture = Snapshot {
            image: Some(RgbaImage::from_pixel(300, 20, Rgba([255, 0, 0, 255]))),
            ..Default::default()
        };
        let text = Snapshot {
            text: Some("글".into()),
            ..Default::default()
        };
        let id = save(&state, picture, 1).unwrap().unwrap();
        let text_id = save(&state, text, 1).unwrap().unwrap();

        let full = state.image(&format!("/full/{id}")).unwrap();
        let thumb = state.image(&format!("/thumb/{id}")).unwrap();
        assert_eq!(images::decode_png(&full).unwrap().width(), 300);
        assert_eq!(images::decode_png(&thumb).unwrap().width(), 240);
        for path in [
            "/full/999",
            "/full/",
            "/thumb/x",
            "/key.bin",
            "/full/../key.bin",
            "/other/1",
        ] {
            assert!(state.image(path).is_none(), "{path}");
        }
        assert!(state.image(&format!("/full/{text_id}")).is_none());
    }

    fn save_text(state: &AppState, text: &str, now: i64) -> i64 {
        let snapshot = Snapshot {
            text: Some(text.into()),
            ..Default::default()
        };
        save(state, snapshot, now).unwrap().unwrap()
    }

    /// Returns the item's id and its files.
    fn save_image(state: &AppState, width: u32, now: i64) -> (i64, Vec<String>) {
        let snapshot = Snapshot {
            image: Some(RgbaImage::from_pixel(width, 20, Rgba([255, 0, 0, 255]))),
            ..Default::default()
        };
        let id = save(state, snapshot, now).unwrap().unwrap();
        let item = state.storage().get(id).unwrap().unwrap().item;
        (
            id,
            item.image_path.into_iter().chain(item.thumb_path).collect(),
        )
    }

    fn count(state: &AppState) -> usize {
        state
            .storage()
            .query("", Filter::All, 2000, 0)
            .unwrap()
            .len()
    }

    #[test]
    fn settings_survive_a_restart() {
        let (dir, state) = state();
        assert_eq!(state.settings(), Settings::default());
        let changed = Settings {
            theme: Theme::Dark,
            max_items: 500,
            ..Settings::default()
        };
        let apps = ["keepass.exe".to_string()];
        state.change_settings(changed.clone(), &apps, 1).unwrap();
        assert_eq!(state.settings(), changed);
        drop(state);

        let state = AppState::open(dir.path(), 2).unwrap().0;
        assert_eq!(state.settings(), changed);
        assert_eq!(state.storage().excluded_apps().unwrap(), apps);
    }

    #[test]
    fn broken_settings_never_cost_history() {
        let (dir, mut state) = state();
        // Kept by the longest period, but not by the usual one.
        let day = 86_400_000;
        for n in 0..3 {
            save_text(&state, &format!("글 {n}"), n);
        }
        for broken in [
            serde_json::json!({ "max_items": 0 }),
            serde_json::json!({ "retention_days": 365, "theme": "from a newer version" }),
            "깨짐".into(),
        ] {
            state.storage().set_value(SETTINGS, &broken, 4).unwrap();
            drop(state);
            state = AppState::open(dir.path(), 60 * day).unwrap().0;
            let settings = state.settings();
            assert!(settings.is_valid());
            assert_eq!(settings.shortcut, Settings::default().shortcut);
            assert_eq!(count(&state), 3);
        }
    }

    #[test]
    fn stored_limits_apply_from_the_first_start() {
        let (dir, state) = state();
        let day = 86_400_000;
        let kept_longer = Settings {
            retention_days: 90,
            ..Settings::default()
        };
        state.change_settings(kept_longer, &[], 1).unwrap();
        save_text(&state, "오래된 글", 1);
        drop(state);
        let state = AppState::open(dir.path(), 60 * day).unwrap().0;
        assert_eq!(count(&state), 1);
    }

    #[test]
    fn lower_limits_remove_items_with_their_image_files() {
        let (_d, state) = state();
        let (image, files) = save_image(&state, 300, 1);
        for n in 0..100 {
            save_text(&state, &format!("글 {n}"), 2 + n);
        }
        assert_eq!(state.storage().count_expired(100, 30, 200).unwrap(), 1);
        assert!(files.iter().all(|file| state.images.load(file).is_ok()));

        let fewer = Settings {
            max_items: 100,
            ..Settings::default()
        };
        state.change_settings(fewer, &[], 200).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|file| state.images.load(file).is_err()));
        assert!(state.storage().get(image).unwrap().is_none());
        assert_eq!(count(&state), 100);
        assert_eq!(state.storage().count_expired(100, 30, 200).unwrap(), 0);
    }

    #[test]
    fn clearing_keeps_pinned_items_and_their_images() {
        let (_d, state) = state();
        let (pinned, kept) = save_image(&state, 300, 1);
        let (_, removed) = save_image(&state, 310, 2);
        save_text(&state, "글", 3);
        state.storage().toggle_pin(pinned).unwrap();
        state.clear().unwrap();
        assert_eq!(count(&state), 1);
        assert!(state.storage().get(pinned).unwrap().is_some());
        assert!(kept.iter().all(|file| state.images.load(file).is_ok()));
        assert!(removed.iter().all(|file| state.images.load(file).is_err()));
    }
}
