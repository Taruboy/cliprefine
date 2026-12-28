//! Encrypted clipboard history: opening, migration and recovery.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, TransactionBehavior};

use crate::core::crypto;

const DB_FILE: &str = "cliprefine.db";
const KEY_FILE: &str = "key.bin";
/// Everything that belongs to one history. The key goes last so that a failed move can be undone.
const HISTORY_FILES: [&str; 5] = [
    DB_FILE,
    "cliprefine.db-wal",
    "cliprefine.db-shm",
    "images",
    KEY_FILE,
];
const SCHEMA_VERSION: i64 = 1;
const MIGRATION_001: &str = include_str!("../../migrations/001_init.sql");

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Crypto(#[from] windows::core::Error),
    #[error(transparent)]
    Random(#[from] getrandom::Error),
    #[error("더 새로운 버전의 ClipRefine에서 만든 기록입니다(형식 {0}).")]
    UnsupportedSchema(i64),
}

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug)]
pub struct Storage {
    conn: Connection,
}

#[derive(Debug)]
pub struct Opened {
    pub storage: Storage,
    /// Where the previous history was moved when it could not be decrypted.
    pub locked_dir: Option<PathBuf>,
}

impl Storage {
    /// Opens the history in `dir`. A history that cannot be decrypted is moved aside, never deleted.
    pub fn open(dir: &Path) -> Result<Opened> {
        fs::create_dir_all(dir)?;
        if let Some(storage) = try_open(dir)? {
            return Ok(Opened {
                storage,
                locked_dir: None,
            });
        }
        let locked_dir = set_aside(dir)?;
        let key = create_key(dir)?;
        Ok(Opened {
            storage: connect(&dir.join(DB_FILE), &key)?,
            locked_dir: Some(locked_dir),
        })
    }
}

/// `None` means the history exists but cannot be decrypted. Other failures, such as a locked
/// database, are errors so that a healthy history is never moved.
fn try_open(dir: &Path) -> Result<Option<Storage>> {
    let Some(key) = load_or_create_key(dir)? else {
        return Ok(None);
    };
    match connect(&dir.join(DB_FILE), &key) {
        Err(StorageError::Sqlite(e)) if e.sqlite_error_code() == Some(ErrorCode::NotADatabase) => {
            Ok(None)
        }
        result => result.map(Some),
    }
}

fn load_or_create_key(dir: &Path) -> Result<Option<[u8; 32]>> {
    match fs::read(dir.join(KEY_FILE)) {
        Ok(sealed) => Ok(crypto::unprotect(&sealed)
            .ok()
            .and_then(|key| key.try_into().ok())),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if dir.join(DB_FILE).try_exists()? {
                Ok(None)
            } else {
                create_key(dir).map(Some)
            }
        }
        Err(e) => Err(e.into()),
    }
}

/// The key reaches the disk before any database is encrypted with it.
fn create_key(dir: &Path) -> Result<[u8; 32]> {
    let key = crypto::random_key()?;
    let temp = dir.join("key.bin.tmp");
    let mut file = File::create(&temp)?;
    file.write_all(&crypto::protect(&key)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, dir.join(KEY_FILE))?;
    Ok(key)
}

fn connect(path: &Path, key: &[u8; 32]) -> Result<Storage> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(3))?;
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    conn.pragma_update(None, "key", format!("x'{hex}'"))?;
    // SQLCipher only notices a wrong key on the first read.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;

    if schema_version(&conn)? > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchema(schema_version(&conn)?));
    }
    conn.execute_batch(
        "PRAGMA temp_store = MEMORY;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if schema_version(&tx)? == 0 {
        tx.execute_batch(MIGRATION_001)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    tx.commit()?;
    Ok(Storage { conn })
}

fn schema_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// Moves the whole history into a new `locked-*` folder, or leaves everything in place on failure.
fn set_aside(dir: &Path) -> Result<PathBuf> {
    let target = create_locked_dir(dir)?;
    let mut moved = Vec::new();
    for name in HISTORY_FILES {
        match fs::rename(dir.join(name), target.join(name)) {
            Ok(()) => moved.push(name),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                for name in moved {
                    let _ = fs::rename(target.join(name), dir.join(name));
                }
                // Only succeeds when the folder is empty, so nothing can be lost here.
                let _ = fs::remove_dir(&target);
                return Err(e.into());
            }
        }
    }
    Ok(target)
}

fn create_locked_dir(dir: &Path) -> Result<PathBuf> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut suffix = 0;
    loop {
        let name = match suffix {
            0 => format!("locked-{millis}"),
            n => format!("locked-{millis}-{n}"),
        };
        match fs::create_dir(dir.join(&name)) {
            Ok(()) => return Ok(dir.join(name)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => suffix += 1,
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopens_with_the_same_key() {
        let dir = tempfile::tempdir().unwrap();
        drop(Storage::open(dir.path()).unwrap());
        assert!(Storage::open(dir.path()).unwrap().locked_dir.is_none());
    }

    #[test]
    fn unreadable_key_preserves_every_file_each_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2 {
            drop(Storage::open(dir.path()).unwrap());
            std::fs::create_dir_all(dir.path().join("images")).unwrap();
            std::fs::write(dir.path().join("images/a.bin"), b"img").unwrap();
            let db = std::fs::read(dir.path().join("cliprefine.db")).unwrap();
            std::fs::write(dir.path().join("key.bin"), b"broken").unwrap();

            let kept = Storage::open(dir.path()).unwrap().locked_dir.unwrap();
            assert_eq!(std::fs::read(kept.join("cliprefine.db")).unwrap(), db);
            assert_eq!(std::fs::read(kept.join("key.bin")).unwrap(), b"broken");
            assert_eq!(std::fs::read(kept.join("images/a.bin")).unwrap(), b"img");
            assert!(seen.insert(kept));
        }
    }

    #[test]
    fn missing_key_preserves_the_database() {
        let dir = tempfile::tempdir().unwrap();
        drop(Storage::open(dir.path()).unwrap());
        std::fs::remove_file(dir.path().join("key.bin")).unwrap();
        let kept = Storage::open(dir.path()).unwrap().locked_dir.unwrap();
        assert!(kept.join("cliprefine.db").exists());
    }

    #[test]
    fn busy_database_is_an_error_and_nothing_moves() {
        let dir = tempfile::tempdir().unwrap();
        let held = Storage::open(dir.path()).unwrap().storage;
        held.conn
            .execute_batch(
                "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; \
             INSERT INTO app_settings VALUES ('k', '1', 0); COMMIT;",
            )
            .unwrap();
        assert!(matches!(
            Storage::open(dir.path()),
            Err(StorageError::Sqlite(_))
        ));
        assert!(dir.path().join("cliprefine.db").exists());
        assert!(dir.path().join("key.bin").exists());
    }

    #[test]
    fn newer_schema_is_rejected_without_changes() {
        let dir = tempfile::tempdir().unwrap();
        let s = Storage::open(dir.path()).unwrap().storage;
        s.conn.pragma_update(None, "user_version", 99).unwrap();
        drop(s);
        assert!(matches!(
            Storage::open(dir.path()),
            Err(StorageError::UnsupportedSchema(99))
        ));
        assert!(dir.path().join("cliprefine.db").exists());
    }
}
