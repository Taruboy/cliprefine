//! Encrypted clipboard history: opening, migration and recovery.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{
    Connection, ErrorCode, OptionalExtension, Params, Row, TransactionBehavior, named_params,
};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::core::crypto;
use crate::core::derive::{self, derive};
use crate::core::images;
use crate::dto::{ClipboardItemDto, ContentType, Filter, Settings};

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
const DAY_MS: i64 = 86_400_000;
/// The key of the stored `Settings`.
pub const SETTINGS: &str = "settings";
const DERIVED_VERSION: &str = "derived_version";
/// Unpinned items that are too old or beyond the newest `:max_items`.
const EXPIRED: &str = "is_pinned = 0 AND (
         last_used_at < :oldest
         OR id NOT IN (
             SELECT id FROM clipboard_items WHERE is_pinned = 0
             ORDER BY last_used_at DESC, id DESC LIMIT :max_items
         )
     )";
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
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error("더 새로운 버전의 ClipRefine에서 만든 기록입니다(형식 {0}).")]
    UnsupportedSchema(i64),
    #[error("이전 기록을 {}(으)로 옮겼지만 새 기록을 만들지 못했습니다: {source}", .locked_dir.display())]
    AfterSetAside {
        locked_dir: PathBuf,
        source: Box<StorageError>,
    },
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

/// A captured clipboard entry, before the database assigns its id and usage data.
/// No `Debug` here or below: it could print clipboard contents.
#[derive(Clone)]
pub struct NewItem {
    pub content_hash: String,
    pub content_type: ContentType,
    pub raw_text: Option<String>,
    pub html_text: Option<String>,
    pub image_path: Option<String>,
    pub thumb_path: Option<String>,
    pub preview_snippet: String,
    pub metadata_json: String,
    pub has_refinement: bool,
    pub is_sensitive: bool,
    pub byte_size: i64,
    pub source_app_name: Option<String>,
    pub source_app_exe: Option<String>,
}

#[derive(Clone)]
pub struct StoredItem {
    pub id: i64,
    pub item: NewItem,
    pub is_pinned: bool,
    pub use_count: i64,
    pub created_at: i64,
    pub last_used_at: i64,
}

impl Storage {
    /// Opens the history in `dir`. A history that cannot be decrypted is moved aside, never deleted.
    pub fn open(dir: &Path) -> Result<Opened> {
        fs::create_dir_all(dir)?;
        // Two instances creating the key at once would leave one history without its key.
        // Windows releases the lock when this handle closes, even after a crash.
        let guard = File::create(dir.join("open.lock"))?;
        guard.lock()?;

        if let Some(storage) = try_open(dir)? {
            return Ok(Opened {
                storage,
                locked_dir: None,
            });
        }
        // Sealing first means that a DPAPI outage moves nothing.
        let key = SealedKey::generate()?;
        let locked_dir = set_aside(dir)?;
        match key
            .save(dir)
            .and_then(|key| connect(&dir.join(DB_FILE), &key))
        {
            Ok(storage) => Ok(Opened {
                storage,
                locked_dir: Some(locked_dir),
            }),
            Err(e) => Err(StorageError::AfterSetAside {
                locked_dir,
                source: Box::new(e),
            }),
        }
    }

    /// Saves an item, or moves the one with the same hash back to the top. Returns its id.
    pub fn upsert(&self, item: &NewItem, now: i64) -> Result<i64> {
        self.write_returning(
            "INSERT INTO clipboard_items (
                 content_hash, content_type, raw_text, html_text, image_path, thumb_path,
                 preview_snippet, metadata_json, has_refinement, is_sensitive, byte_size,
                 source_app_name, source_app_exe, created_at, last_used_at
             ) VALUES (
                 :content_hash, :content_type, :raw_text, :html_text, :image_path, :thumb_path,
                 :preview_snippet, :metadata_json, :has_refinement, :is_sensitive, :byte_size,
                 :source_app_name, :source_app_exe, :now, :now
             )
             ON CONFLICT (content_hash) DO UPDATE SET
                 last_used_at = excluded.last_used_at,
                 use_count = use_count + 1,
                 -- A plain copy of formatted text must not lose the formatting.
                 content_type = CASE WHEN excluded.html_text IS NULL AND html_text IS NOT NULL
                     THEN content_type ELSE excluded.content_type END,
                 metadata_json = CASE WHEN excluded.html_text IS NULL AND html_text IS NOT NULL
                     THEN metadata_json ELSE excluded.metadata_json END,
                 has_refinement = CASE WHEN excluded.html_text IS NULL AND html_text IS NOT NULL
                     THEN has_refinement ELSE excluded.has_refinement END,
                 html_text = COALESCE(excluded.html_text, html_text),
                 preview_snippet = excluded.preview_snippet,
                 is_sensitive = excluded.is_sensitive
             RETURNING id",
            named_params! {
                ":content_hash": item.content_hash,
                ":content_type": item.content_type,
                ":raw_text": item.raw_text,
                ":html_text": item.html_text,
                ":image_path": item.image_path,
                ":thumb_path": item.thumb_path,
                ":preview_snippet": item.preview_snippet,
                ":metadata_json": item.metadata_json,
                ":has_refinement": item.has_refinement,
                ":is_sensitive": item.is_sensitive,
                ":byte_size": item.byte_size,
                ":source_app_name": item.source_app_name,
                ":source_app_exe": item.source_app_exe,
                ":now": now,
            },
        )?
        .ok_or(StorageError::Sqlite(rusqlite::Error::QueryReturnedNoRows))
    }

    /// Describes every text again when an older version of the rules described it.
    /// All or nothing, so that an interrupted run starts over at the next start.
    pub fn refresh_derived(&mut self, now: i64) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if read_value(&tx, DERIVED_VERSION)? == Some(derive::VERSION) {
            return Ok(());
        }
        let ids: Vec<i64> = tx
            .prepare("SELECT id FROM clipboard_items WHERE raw_text IS NOT NULL")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in ids {
            let (text, has_html): (String, bool) = tx.query_row(
                "SELECT raw_text, html_text IS NOT NULL FROM clipboard_items WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let derived = derive(&text, has_html);
            tx.execute(
                "UPDATE clipboard_items SET
                     content_type = ?2, metadata_json = ?3, preview_snippet = ?4,
                     is_sensitive = ?5, has_refinement = ?6
                 WHERE id = ?1",
                (
                    id,
                    derived.content_type,
                    derived.metadata_json,
                    derived.preview_snippet,
                    derived.is_sensitive,
                    derived.has_refinement,
                ),
            )?;
        }
        write_value(&tx, DERIVED_VERSION, &derive::VERSION, now)?;
        Ok(tx.commit()?)
    }

    /// Returns `None` for a value that is missing or unreadable.
    pub fn value<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        read_value(&self.conn, key)
    }

    /// Also true for a value that is unreadable.
    pub fn has_value(&self, key: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM app_settings WHERE key = ?1)";
        Ok(self.conn.query_row(sql, [key], |row| row.get(0))?)
    }

    pub fn set_value(&self, key: &str, value: &impl Serialize, now: i64) -> Result<()> {
        write_value(&self.conn, key, value, now)
    }

    /// Replaces the settings and the whole list of excluded programs, or changes nothing.
    pub fn save_settings(
        &mut self,
        settings: &Settings,
        excluded_apps: &[String],
        now: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        write_value(&tx, SETTINGS, settings, now)?;
        tx.execute("DELETE FROM excluded_apps", [])?;
        let mut seen = HashSet::new();
        for exe in excluded_apps.iter().map(|exe| exe.trim()) {
            if !exe.is_empty() && seen.insert(exe.to_lowercase()) {
                tx.execute(
                    "INSERT INTO excluded_apps (exe_name, created_at) VALUES (?1, ?2)",
                    (exe, now),
                )?;
            }
        }
        Ok(tx.commit()?)
    }

    pub fn get(&self, id: i64) -> Result<Option<StoredItem>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM clipboard_items WHERE id = ?1",
                [id],
                stored_item,
            )
            .optional()?)
    }

    /// Lists items with pinned ones first, then the most recent. `text` is matched literally.
    pub fn query(
        &self,
        text: &str,
        filter: Filter,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ClipboardItemDto>> {
        let filter = match filter {
            Filter::All => "1",
            Filter::Url => "content_type = 'url'",
            Filter::CodeJson => "content_type = 'code_json'",
            Filter::Color => "content_type = 'color'",
            Filter::Image => "content_type = 'image'",
            Filter::Pinned => "is_pinned = 1",
        };
        let text = text.trim();
        // The trigram index cannot find anything shorter than three characters.
        let (search, pattern) = match text.chars().count() {
            0 => (":pattern = ''", String::new()),
            1..=2 => (
                r"(raw_text LIKE :pattern ESCAPE '\' OR source_app_name LIKE :pattern ESCAPE '\')",
                format!("%{}%", escape_like(text)),
            ),
            _ => (
                "id IN (SELECT rowid FROM clipboard_fts WHERE clipboard_fts MATCH :pattern)",
                format!("\"{}\"", text.replace('"', "\"\"")),
            ),
        };
        let mut statement = self.conn.prepare_cached(&format!(
            "SELECT id, content_type, preview_snippet, thumb_path, metadata_json, has_refinement,
                    is_sensitive, source_app_name, source_app_exe, is_pinned, last_used_at
             FROM clipboard_items WHERE {filter} AND {search}
             ORDER BY is_pinned DESC, last_used_at DESC, id DESC
             LIMIT :limit OFFSET :offset"
        ))?;
        let items = statement.query_map(
            named_params! { ":pattern": pattern, ":limit": limit, ":offset": offset },
            list_item,
        )?;
        Ok(items.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves an item back to the top after it was pasted. Returns whether it still exists.
    pub fn mark_used(&self, id: i64, now: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE clipboard_items SET last_used_at = ?2, use_count = use_count + 1 WHERE id = ?1",
            (id, now),
        )?;
        Ok(changed > 0)
    }

    /// Returns the new pin state, or `None` when the item no longer exists.
    pub fn toggle_pin(&self, id: i64) -> Result<Option<bool>> {
        self.write_returning(
            "UPDATE clipboard_items SET is_pinned = 1 - is_pinned WHERE id = ?1
             RETURNING is_pinned",
            [id],
        )
    }

    /// Runs a write that returns at most one value. Unlike `query_row`, it reads to the end,
    /// because SQLite only reports a failed commit on the last step.
    fn write_returning<T: FromSql>(&self, sql: &str, params: impl Params) -> Result<Option<T>> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let mut rows = statement.query(params)?;
        let mut value = None;
        while let Some(row) = rows.next()? {
            value = Some(row.get(0)?);
        }
        Ok(value)
    }

    /// Like the other removals, returns the image files that no longer belong to any item.
    pub fn delete(&self, id: i64) -> Result<Vec<String>> {
        self.delete_where("id = ?1", [id])
    }

    pub fn clear_unpinned(&self) -> Result<Vec<String>> {
        self.delete_where("is_pinned = 0", [])
    }

    /// Removes unpinned items that are too old or beyond the newest `max_items`.
    pub fn gc(&self, max_items: u32, retention_days: u32, now: i64) -> Result<Vec<String>> {
        self.delete_where(
            EXPIRED,
            named_params! {
                ":oldest": now - i64::from(retention_days) * DAY_MS,
                ":max_items": max_items,
            },
        )
    }

    /// How many items `gc` would remove.
    pub fn count_expired(&self, max_items: u32, retention_days: u32, now: i64) -> Result<u32> {
        Ok(self.conn.query_row(
            &format!("SELECT COUNT(*) FROM clipboard_items WHERE {EXPIRED}"),
            named_params! {
                ":oldest": now - i64::from(retention_days) * DAY_MS,
                ":max_items": max_items,
            },
            |row| row.get(0),
        )?)
    }

    fn delete_where(&self, condition: &str, params: impl Params) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(&format!(
            "DELETE FROM clipboard_items WHERE {condition} RETURNING image_path, thumb_path"
        ))?;
        let mut rows = statement.query(params)?;
        let mut files = Vec::new();
        while let Some(row) = rows.next()? {
            files.extend(row.get::<_, Option<String>>(0)?);
            files.extend(row.get::<_, Option<String>>(1)?);
        }
        Ok(files)
    }

    pub fn image_files(&self) -> Result<HashSet<String>> {
        let mut statement = self.conn.prepare(
            "SELECT image_path FROM clipboard_items WHERE image_path IS NOT NULL
             UNION SELECT thumb_path FROM clipboard_items WHERE thumb_path IS NOT NULL",
        )?;
        let files = statement.query_map([], |row| row.get(0))?;
        Ok(files.collect::<rusqlite::Result<_>>()?)
    }

    pub fn excluded_apps(&self) -> Result<Vec<String>> {
        let mut statement = self
            .conn
            .prepare("SELECT exe_name FROM excluded_apps ORDER BY exe_name COLLATE NOCASE")?;
        let apps = statement.query_map([], |row| row.get(0))?;
        Ok(apps.collect::<rusqlite::Result<_>>()?)
    }

    /// The programs that were copied from, the most recent first.
    pub fn source_apps(&self) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT source_app_exe, MAX(last_used_at) AS last FROM clipboard_items
             WHERE source_app_exe IS NOT NULL
             GROUP BY source_app_exe COLLATE NOCASE ORDER BY last DESC LIMIT 50",
        )?;
        let apps = statement.query_map([], |row| row.get(0))?;
        Ok(apps.collect::<rusqlite::Result<_>>()?)
    }
}

impl ToSql for ContentType {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match self {
            Self::PlainText => "plain_text",
            Self::RichText => "rich_text",
            Self::Url => "url",
            Self::CodeJson => "code_json",
            Self::Color => "color",
            Self::Timestamp => "timestamp",
            Self::Image => "image",
        }
        .into())
    }
}

impl FromSql for ContentType {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str()? {
            "plain_text" => Self::PlainText,
            "rich_text" => Self::RichText,
            "url" => Self::Url,
            "code_json" => Self::CodeJson,
            "color" => Self::Color,
            "timestamp" => Self::Timestamp,
            "image" => Self::Image,
            _ => return Err(FromSqlError::InvalidType),
        })
    }
}

fn stored_item(row: &Row) -> rusqlite::Result<StoredItem> {
    Ok(StoredItem {
        id: row.get("id")?,
        item: NewItem {
            content_hash: row.get("content_hash")?,
            content_type: row.get("content_type")?,
            raw_text: row.get("raw_text")?,
            html_text: row.get("html_text")?,
            image_path: row.get("image_path")?,
            thumb_path: row.get("thumb_path")?,
            preview_snippet: row.get("preview_snippet")?,
            metadata_json: row.get("metadata_json")?,
            has_refinement: row.get("has_refinement")?,
            is_sensitive: row.get("is_sensitive")?,
            byte_size: row.get("byte_size")?,
            source_app_name: row.get("source_app_name")?,
            source_app_exe: row.get("source_app_exe")?,
        },
        is_pinned: row.get("is_pinned")?,
        use_count: row.get("use_count")?,
        created_at: row.get("created_at")?,
        last_used_at: row.get("last_used_at")?,
    })
}

fn list_item(row: &Row) -> rusqlite::Result<ClipboardItemDto> {
    let id = row.get("id")?;
    let thumb: Option<String> = row.get("thumb_path")?;
    Ok(ClipboardItemDto {
        id,
        content_type: row.get("content_type")?,
        preview_snippet: row.get("preview_snippet")?,
        thumb_path: thumb.map(|_| images::address("thumb", id)),
        metadata_json: row.get("metadata_json")?,
        has_refinement: row.get("has_refinement")?,
        is_sensitive: row.get("is_sensitive")?,
        source_app_name: row.get("source_app_name")?,
        source_app_exe: row.get("source_app_exe")?,
        is_pinned: row.get("is_pinned")?,
        last_used_at: row.get("last_used_at")?,
    })
}

fn read_value<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT value_json FROM app_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?;
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
}

fn write_value(conn: &Connection, key: &str, value: &impl Serialize, now: i64) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
        (key, serde_json::to_string(value)?, now),
    )?;
    Ok(())
}

fn escape_like(text: &str) -> String {
    text.replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_")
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
                SealedKey::generate()?.save(dir).map(Some)
            }
        }
        Err(e) => Err(e.into()),
    }
}

struct SealedKey {
    key: [u8; 32],
    sealed: Vec<u8>,
}

impl SealedKey {
    fn generate() -> Result<Self> {
        let key = crypto::random_key()?;
        let sealed = crypto::protect(&key)?;
        Ok(Self { key, sealed })
    }

    /// The key reaches the disk before any database is encrypted with it.
    fn save(self, dir: &Path) -> Result<[u8; 32]> {
        let temp = dir.join("key.bin.tmp");
        let mut file = File::create(&temp)?;
        file.write_all(&self.sealed)?;
        file.sync_all()?;
        drop(file);
        fs::rename(temp, dir.join(KEY_FILE))?;
        Ok(self.key)
    }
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

    fn open() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::open(dir.path()).unwrap().storage;
        (dir, storage)
    }

    fn text(hash: &str, raw: &str) -> NewItem {
        NewItem {
            content_hash: hash.into(),
            content_type: ContentType::PlainText,
            raw_text: Some(raw.into()),
            html_text: None,
            image_path: None,
            thumb_path: None,
            preview_snippet: raw.into(),
            metadata_json: "{}".into(),
            has_refinement: false,
            is_sensitive: false,
            byte_size: raw.len() as i64,
            source_app_name: Some("Notepad".into()),
            source_app_exe: None,
        }
    }

    fn found(s: &Storage, q: &str) -> Vec<i64> {
        s.query(q, Filter::All, 50, 0)
            .unwrap()
            .iter()
            .map(|i| i.id)
            .collect()
    }

    #[test]
    fn every_content_type_is_stored_under_its_ipc_name() {
        use ContentType::*;
        let (_d, s) = open();
        for (kind, name) in [
            (PlainText, "plain_text"),
            (RichText, "rich_text"),
            (Url, "url"),
            (CodeJson, "code_json"),
            (Color, "color"),
            (Timestamp, "timestamp"),
            (Image, "image"),
        ] {
            let mut item = text(name, "본문");
            item.content_type = kind;
            let id = s.upsert(&item, 1).unwrap();
            assert_eq!(s.get(id).unwrap().unwrap().item.content_type, kind);
            let stored: String = s
                .conn
                .query_row(
                    "SELECT content_type FROM clipboard_items WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(stored, name);
            assert_eq!(serde_json::to_value(kind).unwrap(), name);
        }
    }

    #[test]
    fn duplicate_hash_updates_the_existing_pinned_item() {
        let (_d, s) = open();
        let id = s.upsert(&text("h", "본문"), 1_000).unwrap();
        assert_eq!(s.toggle_pin(id).unwrap(), Some(true));
        assert_eq!(s.upsert(&text("h", "본문"), 2_000).unwrap(), id);
        let got = s.get(id).unwrap().unwrap();
        assert_eq!(
            (
                got.created_at,
                got.last_used_at,
                got.use_count,
                got.is_pinned
            ),
            (1_000, 2_000, 2, true)
        );
        assert_eq!(found(&s, "").len(), 1);
    }

    #[test]
    fn a_used_item_moves_to_the_top() {
        let (_d, s) = open();
        let first = s.upsert(&text("a", "가"), 1).unwrap();
        let second = s.upsert(&text("b", "나"), 2).unwrap();
        assert!(s.mark_used(first, 3).unwrap());
        assert_eq!(found(&s, ""), [first, second]);
        assert_eq!(s.get(first).unwrap().unwrap().use_count, 2);
        assert!(!s.mark_used(999, 4).unwrap());
    }

    #[test]
    fn recopy_never_loses_html() {
        let (_d, s) = open();
        let mut html = text("h", "본문");
        html.html_text = Some("<b>본문</b>".into());
        let id = s.upsert(&text("h", "본문"), 1).unwrap();
        s.upsert(&html, 2).unwrap();
        s.upsert(&text("h", "본문"), 3).unwrap();
        assert_eq!(
            s.get(id).unwrap().unwrap().item.html_text.as_deref(),
            Some("<b>본문</b>")
        );
    }

    #[test]
    fn searches_korean_with_two_and_three_letters() {
        let (_d, s) = open();
        let id = s.upsert(&text("a", "스마트 클립보드 정제기"), 1).unwrap();
        s.upsert(&text("b", "다른 내용"), 2).unwrap();
        for q in ["정제", "클립보", "보드 정", "  정제  "] {
            assert_eq!(found(&s, q), [id], "{q}");
        }
        assert_eq!(found(&s, "없는말").len(), 0);
        assert_eq!(found(&s, "notepad").len(), 2);
    }

    #[test]
    fn search_treats_symbols_literally() {
        let (_d, s) = open();
        let id = s
            .upsert(&text("a", r#"100% a_b "인용" C:\tmp x*y"#), 1)
            .unwrap();
        s.upsert(&text("b", "100 axb 인용 Ctmp xzy"), 2).unwrap();
        for q in [
            "0%",
            "_b",
            r#"""#,
            r"\",
            "*y",
            "100%",
            "a_b",
            r#""인용""#,
            r"C:\tmp",
            "x*y",
        ] {
            assert_eq!(found(&s, q), [id], "{q}");
        }
    }

    #[test]
    fn orders_pinned_first_then_recent_and_filters() {
        let (_d, s) = open();
        let a = s.upsert(&text("a", "가"), 1).unwrap();
        let mut url = text("b", "https://a.com");
        url.content_type = ContentType::Url;
        let b = s.upsert(&url, 2).unwrap();
        let c = s.upsert(&text("c", "다"), 3).unwrap();
        s.toggle_pin(a).unwrap();
        assert_eq!(found(&s, ""), [a, c, b]);
        let ids = |f| {
            s.query("", f, 50, 0)
                .unwrap()
                .iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Filter::Url), [b]);
        assert_eq!(ids(Filter::Pinned), [a]);
        assert_eq!(s.query("", Filter::All, 1, 1).unwrap()[0].id, c);
    }

    #[test]
    fn stored_text_never_appears_on_disk() {
        let (d, s) = open();
        let mut i = text("a", "PLAINTEXTMARKER");
        i.html_text = Some("<p>PLAINTEXTMARKER</p>".into());
        i.preview_snippet = "PLAINTEXTMARKER".into();
        s.upsert(&i, 1).unwrap();
        for f in ["cliprefine.db", "cliprefine.db-wal"] {
            let bytes = std::fs::read(d.path().join(f)).unwrap();
            assert!(!bytes.is_empty(), "{f}");
            assert!(!bytes.windows(15).any(|w| w == b"PLAINTEXTMARKER"), "{f}");
        }
    }

    const DAY: i64 = 86_400_000;

    #[test]
    fn gc_limits_count_without_counting_pinned_items() {
        let (_d, s) = open();
        let ids: Vec<i64> = (0..5)
            .map(|n| s.upsert(&text(&n.to_string(), "본문"), n).unwrap())
            .collect();
        s.toggle_pin(ids[0]).unwrap();
        s.gc(2, 30, 10).unwrap();
        assert_eq!(found(&s, ""), [ids[0], ids[4], ids[3]]);
    }

    #[test]
    fn gc_expires_only_items_older_than_the_limit() {
        let (_d, s) = open();
        let now = 100 * DAY;
        let old = s.upsert(&text("old", "본문"), now - 30 * DAY - 1).unwrap();
        let edge = s.upsert(&text("edge", "본문"), now - 30 * DAY).unwrap();
        let pinned = s.upsert(&text("pin", "본문"), 0).unwrap();
        s.toggle_pin(pinned).unwrap();
        s.gc(1000, 30, now).unwrap();
        assert!(s.get(old).unwrap().is_none());
        assert_eq!(found(&s, ""), [pinned, edge]);
    }

    #[test]
    fn removal_returns_image_files_and_clears_the_search_index() {
        let (_d, s) = open();
        let mut img = text("i", "지울내용");
        img.image_path = Some("i.bin".into());
        img.thumb_path = Some("thumb_i.bin".into());
        let id = s.upsert(&img, 1).unwrap();
        assert_eq!(s.delete(id).unwrap(), ["i.bin", "thumb_i.bin"]);
        assert!(s.delete(id).unwrap().is_empty());
        assert_eq!(found(&s, "지울내용").len(), 0);
        // rank = 1이면 검색 인덱스를 원본 테이블과도 비교한다.
        s.conn
            .execute_batch(
                "INSERT INTO clipboard_fts(clipboard_fts, rank) VALUES ('integrity-check', 1)",
            )
            .unwrap();
    }

    #[test]
    fn clear_keeps_pinned_items() {
        let (_d, s) = open();
        let keep = s.upsert(&text("a", "본문"), 1).unwrap();
        s.upsert(&text("b", "본문"), 2).unwrap();
        s.toggle_pin(keep).unwrap();
        s.clear_unpinned().unwrap();
        assert_eq!(found(&s, ""), [keep]);
    }

    #[test]
    fn instances_starting_together_share_one_key() {
        for _ in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            let start = std::sync::Barrier::new(2);
            let opened = std::thread::scope(|scope| {
                [(); 2]
                    .map(|_| {
                        scope.spawn(|| {
                            start.wait();
                            Storage::open(dir.path())
                        })
                    })
                    .map(|thread| thread.join().unwrap())
            });
            for result in opened {
                result.unwrap();
            }
            assert!(Storage::open(dir.path()).unwrap().locked_dir.is_none());
        }
    }

    #[test]
    fn failed_commit_is_reported_as_an_error() {
        let (_d, s) = open();
        let id = s.upsert(&text("a", "본문"), 1).unwrap();
        // A deferred foreign key is only checked when the statement commits.
        s.conn
            .execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY);
                 CREATE TABLE child (p REFERENCES parent DEFERRABLE INITIALLY DEFERRED);
                 CREATE TRIGGER fail_insert AFTER INSERT ON clipboard_items
                     BEGIN INSERT INTO child VALUES (999); END;
                 CREATE TRIGGER fail_update AFTER UPDATE ON clipboard_items
                     BEGIN INSERT INTO child VALUES (999); END;",
            )
            .unwrap();
        let saved = s.upsert(&text("b", "본문"), 2);
        assert_eq!(found(&s, ""), [id]);
        assert!(saved.is_err(), "upsert reported {saved:?}");
        let pinned = s.toggle_pin(id);
        assert!(!s.get(id).unwrap().unwrap().is_pinned);
        assert!(pinned.is_err(), "toggle_pin reported {pinned:?}");
    }

    #[test]
    fn error_after_moving_history_says_where_it_went() {
        let dir = tempfile::tempdir().unwrap();
        drop(Storage::open(dir.path()).unwrap());
        fs::write(dir.path().join(KEY_FILE), b"broken").unwrap();
        // A folder in the way of the temporary file makes writing the new key fail.
        fs::create_dir(dir.path().join("key.bin.tmp")).unwrap();

        let message = Storage::open(dir.path()).unwrap_err().to_string();
        let kept = locked_dirs(dir.path());
        assert_eq!(kept.len(), 1);
        assert!(kept[0].join(DB_FILE).exists());
        assert!(
            message.contains(&kept[0].display().to_string()),
            "{message}"
        );
    }

    #[test]
    fn set_aside_history_opens_again_with_its_own_key() {
        for bad_key in [
            b"broken".to_vec(),
            crypto::protect(&crypto::random_key().unwrap()).unwrap(),
        ] {
            let (source, s) = open();
            s.upsert(&text("a", "최근 항목"), 1).unwrap();
            // Copying while it is open keeps the item in the WAL, as after a crash.
            let dir = tempfile::tempdir().unwrap();
            for name in [DB_FILE, "cliprefine.db-wal"] {
                fs::copy(source.path().join(name), dir.path().join(name)).unwrap();
            }
            fs::write(dir.path().join(KEY_FILE), bad_key).unwrap();

            let kept = Storage::open(dir.path()).unwrap().locked_dir.unwrap();
            fs::copy(source.path().join(KEY_FILE), kept.join(KEY_FILE)).unwrap();
            let recovered = Storage::open(&kept).unwrap();
            assert!(recovered.locked_dir.is_none());
            assert_eq!(found(&recovered.storage, "최근 항목").len(), 1);
        }
    }

    #[test]
    fn failed_move_leaves_the_history_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        drop(Storage::open(dir.path()).unwrap());
        let db = fs::read(dir.path().join(DB_FILE)).unwrap();
        fs::write(dir.path().join(KEY_FILE), b"broken").unwrap();
        fs::create_dir(dir.path().join("images")).unwrap();
        let _held = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .share_mode(0)
            .open(dir.path().join("images/a.bin"))
            .unwrap();

        assert!(matches!(
            Storage::open(dir.path()),
            Err(StorageError::Io(_))
        ));
        assert_eq!(fs::read(dir.path().join(DB_FILE)).unwrap(), db);
        assert!(dir.path().join(KEY_FILE).exists());
        assert!(locked_dirs(dir.path()).is_empty());
    }

    fn locked_dirs(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                let name = path.file_name().unwrap().to_string_lossy();
                name.starts_with("locked-")
            })
            .collect()
    }

    #[test]
    fn formatted_recopy_upgrades_the_type_and_plain_recopy_keeps_it() {
        let (_d, s) = open();
        let mut rich = text("h", "본문");
        rich.content_type = ContentType::RichText;
        rich.html_text = Some("<b>본문</b>".into());
        let kind = |id| s.get(id).unwrap().unwrap().item.content_type;
        let id = s.upsert(&text("h", "본문"), 1).unwrap();
        s.upsert(&rich, 2).unwrap();
        assert_eq!(kind(id), ContentType::RichText);
        s.upsert(&text("h", "본문"), 3).unwrap();
        assert_eq!(kind(id), ContentType::RichText);
    }

    #[test]
    fn recopy_refreshes_masking() {
        let (_d, s) = open();
        let mut hidden = text("h", "값");
        hidden.is_sensitive = true;
        hidden.preview_snippet = "••••••••".into();
        let id = s.upsert(&text("h", "값"), 1).unwrap();
        s.upsert(&hidden, 2).unwrap();
        let item = s.get(id).unwrap().unwrap().item;
        assert!(item.is_sensitive);
        assert_eq!(item.preview_snippet, "••••••••");
    }

    #[test]
    fn excluded_apps_ignore_case_and_are_replaced_as_a_whole() {
        let (_d, mut s) = open();
        let settings = Settings::default();
        s.save_settings(
            &settings,
            &[
                "notepad.exe".into(),
                " NOTEPAD.EXE ".into(),
                "".into(),
                "KeePass.exe".into(),
            ],
            1,
        )
        .unwrap();
        assert_eq!(s.excluded_apps().unwrap(), ["KeePass.exe", "notepad.exe"]);
        s.save_settings(&settings, &["code.exe".into()], 2).unwrap();
        assert_eq!(s.excluded_apps().unwrap(), ["code.exe"]);
    }

    #[test]
    fn suggests_the_apps_copied_from_most_recently() {
        let (_d, s) = open();
        for (at, exe) in [(1, "a.exe"), (2, "b.exe"), (3, "A.EXE"), (4, "")] {
            let mut item = text(&at.to_string(), "본문");
            item.source_app_exe = (!exe.is_empty()).then(|| exe.into());
            s.upsert(&item, at).unwrap();
        }
        let apps = s.source_apps().unwrap();
        assert_eq!(apps.len(), 2);
        assert!(apps[0].eq_ignore_ascii_case("a.exe"));
        assert_eq!(apps[1], "b.exe");
    }

    #[test]
    fn lists_every_referenced_image_file() {
        let (_d, s) = open();
        let mut image = text("i", "");
        image.image_path = Some("i.bin".into());
        image.thumb_path = Some("thumb_i.bin".into());
        s.upsert(&image, 1).unwrap();
        s.upsert(&text("t", "글"), 2).unwrap();
        assert_eq!(
            s.image_files().unwrap(),
            ["i.bin".to_string(), "thumb_i.bin".into()].into()
        );
    }

    #[test]
    fn the_list_shows_images_by_address() {
        let (_d, s) = open();
        let mut image = text("i", "");
        image.thumb_path = Some("thumb_i.bin".into());
        let id = s.upsert(&image, 2).unwrap();
        s.upsert(&text("t", "글"), 1).unwrap();
        let items = s.query("", Filter::All, 50, 0).unwrap();
        assert_eq!(
            items[0].thumb_path,
            Some(format!("http://clip-image.localhost/thumb/{id}"))
        );
        assert!(items[1].thumb_path.is_none());
    }

    #[test]
    fn older_items_are_derived_again_only_once() {
        let (_d, mut s) = open();
        let mut old = text("a", "https://a.com/?utm_source=x");
        old.preview_snippet = "낡은 값".into();
        let id = s.upsert(&old, 5).unwrap();
        s.toggle_pin(id).unwrap();
        s.refresh_derived(10).unwrap();
        let got = s.get(id).unwrap().unwrap();
        assert!(got.item.content_type == ContentType::Url && got.item.has_refinement);
        assert_eq!(got.item.preview_snippet, "https://a.com/?utm_source=x");
        assert_eq!(got.item.metadata_json, r#"{"host":"a.com"}"#);
        assert_eq!(
            (got.last_used_at, got.use_count, got.is_pinned),
            (5, 1, true)
        );
        s.conn
            .execute("UPDATE clipboard_items SET preview_snippet = '그대로'", [])
            .unwrap();
        s.refresh_derived(11).unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().item.preview_snippet, "그대로");
    }

    #[test]
    fn a_failed_refresh_changes_nothing_and_runs_again() {
        let (_d, mut s) = open();
        let ids = ["https://a.com/1", "https://a.com/2"].map(|t| s.upsert(&text(t, t), 1).unwrap());
        s.conn.execute_batch(&format!(
            "CREATE TRIGGER fail BEFORE UPDATE ON clipboard_items WHEN old.id = {} BEGIN SELECT RAISE(ABORT, 'x'); END;", ids[1],
        )).unwrap();
        assert!(s.refresh_derived(2).is_err());
        assert!(s.get(ids[0]).unwrap().unwrap().item.content_type == ContentType::PlainText);
        s.conn.execute_batch("DROP TRIGGER fail").unwrap();
        s.refresh_derived(3).unwrap();
        assert!(
            ids.iter()
                .all(|id| s.get(*id).unwrap().unwrap().item.content_type == ContentType::Url)
        );
    }

    #[test]
    fn plain_recopy_keeps_the_refinement_of_formatted_text() {
        let (_d, s) = open();
        let mut rich = text("h", "본문");
        rich.html_text = Some("<b>본문</b>".into());
        rich.has_refinement = true;
        let id = s.upsert(&rich, 1).unwrap();
        s.upsert(&text("h", "본문"), 2).unwrap();
        assert!(s.get(id).unwrap().unwrap().item.has_refinement);
    }
}
