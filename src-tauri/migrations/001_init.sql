CREATE TABLE IF NOT EXISTS clipboard_items (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    content_hash    TEXT    NOT NULL UNIQUE,
    content_type    TEXT    NOT NULL CHECK (content_type IN (
                        'plain_text', 'rich_text', 'url',
                        'code_json', 'color', 'timestamp', 'image'
                    )),
    raw_text        TEXT,
    html_text       TEXT,
    image_path      TEXT,
    thumb_path      TEXT,
    preview_snippet TEXT    NOT NULL,
    metadata_json   TEXT    NOT NULL DEFAULT '{}',
    has_refinement  INTEGER NOT NULL DEFAULT 0,
    is_sensitive    INTEGER NOT NULL DEFAULT 0,
    byte_size       INTEGER NOT NULL DEFAULT 0,
    source_app_name TEXT,
    source_app_exe  TEXT,
    is_pinned       INTEGER NOT NULL DEFAULT 0,
    use_count       INTEGER NOT NULL DEFAULT 1,
    created_at      INTEGER NOT NULL,
    last_used_at    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_items_list_order
    ON clipboard_items (is_pinned DESC, last_used_at DESC);

CREATE INDEX IF NOT EXISTS idx_items_type_order
    ON clipboard_items (content_type, is_pinned DESC, last_used_at DESC);

CREATE INDEX IF NOT EXISTS idx_items_cleanup
    ON clipboard_items (is_pinned, last_used_at ASC);

CREATE VIRTUAL TABLE IF NOT EXISTS clipboard_fts USING fts5 (
    raw_text,
    source_app_name,
    content='clipboard_items',
    content_rowid='id',
    tokenize='trigram'
);

CREATE TRIGGER IF NOT EXISTS trg_items_ai AFTER INSERT ON clipboard_items BEGIN
    INSERT INTO clipboard_fts(rowid, raw_text, source_app_name)
    VALUES (new.id, COALESCE(new.raw_text, ''), COALESCE(new.source_app_name, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_items_ad AFTER DELETE ON clipboard_items BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, raw_text, source_app_name)
    VALUES ('delete', old.id, COALESCE(old.raw_text, ''), COALESCE(old.source_app_name, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_items_au AFTER UPDATE OF raw_text, source_app_name ON clipboard_items BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, raw_text, source_app_name)
    VALUES ('delete', old.id, COALESCE(old.raw_text, ''), COALESCE(old.source_app_name, ''));
    INSERT INTO clipboard_fts(rowid, raw_text, source_app_name)
    VALUES (new.id, COALESCE(new.raw_text, ''), COALESCE(new.source_app_name, ''));
END;

CREATE TABLE IF NOT EXISTS excluded_apps (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    exe_name   TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    label      TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key        TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
