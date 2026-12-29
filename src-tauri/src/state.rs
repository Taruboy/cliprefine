//! What the commands and the clipboard watcher share.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::images::ImageStore;
use crate::core::storage::{Storage, StorageError};

// Fixed until the settings screen exists (M6).
const MAX_ITEMS: u32 = 1000;
const RETENTION_DAYS: u32 = 30;

pub struct AppState {
    storage: Mutex<Storage>,
    pub images: ImageStore,
    pub paused: AtomicBool,
}

impl AppState {
    /// Also returns where an unreadable history was moved, if there was one.
    pub fn open(dir: &Path, now: i64) -> Result<(Self, Option<PathBuf>), StorageError> {
        let opened = Storage::open(dir)?;
        let state = Self {
            storage: Mutex::new(opened.storage),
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

    /// Holds the history until the files are gone, so that the same image cannot be saved again
    /// in between.
    pub fn delete(&self, id: i64) -> Result<(), StorageError> {
        let storage = self.storage();
        let files = storage.delete(id)?;
        // The sweep at the next start removes whatever is left.
        let _ = self.images.remove(&files);
        Ok(())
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
        let files = storage.gc(MAX_ITEMS, RETENTION_DAYS, now)?;
        // The sweep at the next start removes whatever is left.
        let _ = self.images.remove(&files);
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
}
