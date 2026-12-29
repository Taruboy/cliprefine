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
}
