# M1: 프로젝트 생성과 암호화 저장소 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 실행되는 Tauri 앱과, 클립보드 항목을 암호화해 저장·검색·정리하는 저장소를 만든다.

**Architecture:** `Storage`가 SQLCipher 연결 하나를 소유하고 저장, 검색, 정리를 맡는다. DB 키는 `crypto.rs`가 Windows DPAPI로 보호한다. 화면과 클립보드 감시는 M2 이후에 연결한다.

**Tech Stack:** Tauri 2, React 19, TypeScript, Vite, Tailwind CSS v4, Rust, rusqlite 0.32(SQLCipher), windows 0.58

**Spec:** [설계 보완 문서](../specs/2026-12-28-cliprefine-design.md)(우선), [개발 명세서](../../cliprefine-spec.md)

## Global Constraints

- 저장 위치: `%LOCALAPPDATA%/ClipRefine/`의 `cliprefine.db`, `key.bin`, `images/`
- `rusqlite = { version = "0.32", features = ["bundled-sqlcipher-vendored-openssl"] }`, `windows = "0.58"`
- 테스트 밖에서 `unwrap()`을 쓰지 않는다. Win32가 할당한 메모리는 Drop 가드로 해제한다.
- 클립보드 내용과 키를 로그나 오류 메시지에 넣지 않는다.
- 시각은 모두 Unix 밀리초 `i64`다.
- 테스트는 임시 폴더만 사용하고 실제 `%LOCALAPPDATA%/ClipRefine`을 건드리지 않는다.
- 모듈 이름이 `core`이므로 내부 경로는 항상 `crate::core::...`로 쓴다.

## Review Focus

1. 검색어에 `%`, `_`, `"`, `*`, `\`가 있을 때: 특수 기능이 아니라 글자 그대로 찾는다. (Task 4)
2. 다른 프로세스가 DB를 잠갔을 때: 키 오류로 오인해 파일을 옮기지 않고 오류를 돌려준다. (Task 3)
3. 키 문제가 두 번 이상 생겼을 때: 먼저 보존한 폴더를 덮어쓰지 않는다. (Task 3)
4. 고정한 항목을 다시 복사했을 때: 고정이 풀리지 않고 항목도 늘지 않는다. (Task 4)
5. 서식 없이 저장된 글을 서식과 함께 다시 복사했을 때와 그 반대: 가지고 있던 HTML을 잃지 않는다. (Task 4)

## 파일 구조

| 파일 | 역할 |
|---|---|
| `.openssl/` | 미리 빌드한 OpenSSL(이미 만들어 둠, 커밋하지 않음) |
| `src-tauri/.cargo/config.toml` | `.openssl/` 경로(커밋하지 않음) |
| `src-tauri/migrations/001_init.sql` | 테이블, 인덱스, FTS5, 트리거 |
| `src-tauri/src/dto.rs` | `ContentType`, `ClipboardItemDto` |
| `src-tauri/src/core/crypto.rs` | DPAPI 보호와 해제, 키 생성 |
| `src-tauri/src/core/storage.rs` | DB 열기, 복구용 보존, 저장, 검색, 정리 |
| `src-tauri/src/lib.rs` | 앱 시작 때 저장소 열기 |

---

### Task 1: 실행되는 앱 뼈대

**Files:**
- Create: Tauri `react-ts` 템플릿 전체, `src-tauri/.cargo/config.toml`, `.gitignore`
- Modify: `package.json`, `vite.config.ts`, `src/index.css`, `src/App.tsx`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`

**Interfaces:**
- Produces: Rust 라이브러리 크레이트 `cliprefine_lib`, 진입점 `pub fn run()`

- [ ] **Step 1: 저장소 초기화.** `git init -b main` 후 `docs/`를 첫 커밋으로 남긴다: `docs: add ClipRefine spec, design and M1 plan`
- [ ] **Step 2: 템플릿 생성.** 작업 폴더가 비어 있지 않으므로 스크래치패드에서 `npm create tauri-app@4.7.5 cliprefine -- --template react-ts --manager npm --yes`를 실행하고, 결과를 프로젝트 루트로 복사한다. 기존 `docs/`는 덮어쓰지 않는다.
- [ ] **Step 3: 이름과 의존성 설정.**
  - 제품 이름 `ClipRefine`, 식별자 `io.cliprefine.desktop`, 패키지와 크레이트 이름 `cliprefine`, 라이브러리 이름 `cliprefine_lib`
  - npm: 템플릿 버전을 쓰되 React는 19, `tailwindcss`와 `@tailwindcss/vite`는 4를 추가한다. `vite.config.ts`에 플러그인을 등록하고 `src/index.css`에 `@import "tailwindcss";`를 넣는다. 템플릿의 opener 플러그인과 예제 명령은 제거한다.
  - Rust: Global Constraints의 두 크레이트와 `serde`, `serde_json`, `thiserror = "2"`, `getrandom = "0.4"`, 개발용 `tempfile = "3"`. `windows` 기능은 `Win32_Foundation`, `Win32_Security_Cryptography`, `Win32_UI_WindowsAndMessaging`
  - `src-tauri/.cargo/config.toml`: 이미 빌드해 둔 OpenSSL을 재사용한다. OpenSSL을 새로 빌드하면 약 15분, 재사용하면 DB 관련 크레이트 전체가 1분 안에 빌드된다(2026-12-28 이 PC에서 13~48초 측정, Tauri 제외).

```toml
[env]
OPENSSL_NO_VENDOR = "1"
OPENSSL_STATIC = "1"
OPENSSL_DIR = { value = "../.openssl", relative = true }
```

  - `.gitignore`에 `/.openssl/`과 `/src-tauri/.cargo/`를 추가한다. 이 두 폴더가 없는 PC에서는 OpenSSL을 소스에서 빌드하며, 이때 `OPENSSL_SRC_PERL`을 `C:/Strawberry/perl/bin/perl.exe`로 지정한다.
  - `relative = true`의 기준은 `.cargo`가 있는 `src-tauri`다. Step 5의 `cargo build`가 OpenSSL을 새로 컴파일하기 시작하면 이 경로부터 확인한다.

- [ ] **Step 4: 화면 정리.** `src/App.tsx`는 `ClipRefine` 제목만 표시한다.
- [ ] **Step 5: 확인.** `npm run build`와 `cargo build`(폴더 `src-tauri`)를 동시에 실행한다. Expected: 둘 다 종료 코드 0
- [ ] **Step 6: 커밋.** `chore: scaffold Tauri app`

### Task 2: 키 보호

**Files:**
- Create: `src-tauri/src/core/mod.rs`, `src-tauri/src/core/crypto.rs`(테스트 포함)
- Modify: `src-tauri/src/lib.rs`(`pub mod core;`)

**Interfaces:**
- Produces:
  - `pub fn protect(data: &[u8]) -> windows::core::Result<Vec<u8>>`
  - `pub fn unprotect(data: &[u8]) -> windows::core::Result<Vec<u8>>`
  - `pub fn random_key() -> Result<[u8; 32], getrandom::Error>`

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
#[test]
fn protect_round_trips_and_hides_data() {
    let sealed = protect(b"PLAINTEXTMARKER").unwrap();
    assert!(!sealed.windows(15).any(|w| w == b"PLAINTEXTMARKER"));
    assert_eq!(unprotect(&sealed).unwrap(), b"PLAINTEXTMARKER");
}

#[test]
fn unprotect_rejects_damaged_data() {
    let mut sealed = protect(b"secret").unwrap();
    let last = sealed.len() - 1;
    sealed[last] ^= 0xff;
    assert!(unprotect(&sealed).is_err());
    assert!(unprotect(&[]).is_err());
}

#[test]
fn random_keys_differ() {
    assert_ne!(random_key().unwrap(), random_key().unwrap());
}
```

- [ ] **Step 2: 실패 확인.** `cargo test crypto` → 함수가 없어 컴파일 실패
- [ ] **Step 3: 구현.** `CryptProtectData`와 `CryptUnprotectData`를 `CRYPTPROTECT_UI_FORBIDDEN`으로 호출한다. 출력 버퍼는 `LocalFree`를 부르는 Drop 가드에 담는다. 키는 `getrandom::fill`로 만든다.
- [ ] **Step 4: 통과 확인.** `cargo test crypto` → 3 passed
- [ ] **Step 5: 커밋.** `feat: protect the database key with DPAPI`

### Task 3: 암호화 DB 열기와 기존 파일 보존

**Files:**
- Create: `src-tauri/migrations/001_init.sql`, `src-tauri/src/core/storage.rs`(테스트 포함)
- Modify: `src-tauri/src/core/mod.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: Task 2의 `protect`, `unprotect`, `random_key`
- Produces:
  - `pub struct Storage { conn: rusqlite::Connection }`
  - `pub struct Opened { pub storage: Storage, pub locked_dir: Option<PathBuf> }`(둘 다 테스트의 `unwrap`과 `matches!`에 필요한 `Debug` 구현)
  - `pub fn Storage::open(dir: &Path) -> Result<Opened, StorageError>`
  - `pub enum StorageError { Sqlite(rusqlite::Error), Io(std::io::Error), Crypto(windows::core::Error), Random(getrandom::Error), UnsupportedSchema(i64) }`(`thiserror`)

- [ ] **Step 1: 마이그레이션 작성.** 명세서 4.2의 DDL을 옮기되 맨 위 PRAGMA 네 줄은 빼고, `has_refinement` 다음에 `is_sensitive INTEGER NOT NULL DEFAULT 0,`을 추가한다.
- [ ] **Step 2: 실패하는 테스트 작성**

```rust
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
    held.conn.execute_batch(
        "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; \
         INSERT INTO app_settings VALUES ('k', '1', 0); COMMIT;").unwrap();
    assert!(matches!(Storage::open(dir.path()), Err(StorageError::Sqlite(_))));
    assert!(dir.path().join("cliprefine.db").exists());
    assert!(dir.path().join("key.bin").exists());
}

#[test]
fn newer_schema_is_rejected_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Storage::open(dir.path()).unwrap().storage;
    s.conn.pragma_update(None, "user_version", 99).unwrap();
    drop(s);
    assert!(matches!(Storage::open(dir.path()), Err(StorageError::UnsupportedSchema(99))));
    assert!(dir.path().join("cliprefine.db").exists());
}
```

- [ ] **Step 3: 실패 확인.** `cargo test storage` → `Storage`가 없어 컴파일 실패
- [ ] **Step 4: `Storage::open` 구현.** 아래 표대로 처리한다.

| 상태 | 처리 |
|---|---|
| 키와 DB가 모두 없음 | 키를 만들어 `key.bin.tmp`에 쓰고 `key.bin`으로 바꾼 뒤 DB 생성 |
| 키 해제 실패, 길이가 32바이트가 아님, 키 없이 DB만 있음, `ErrorCode::NotADatabase` | 보존 후 새로 시작 |
| 파일을 읽을 수 없음, DB 잠김, 그 밖의 오류 | 아무것도 옮기지 않고 오류 반환 |

  - 보존: `cliprefine.db`, `-wal`, `-shm`, `key.bin`, `images/` 중 있는 것을 `locked-{밀리초}`로 옮긴다. 폴더가 이미 있으면 `-1`, `-2`를 붙인다. DB 연결을 먼저 닫는다.
  - 연결 순서: `busy_timeout` 3초 → `PRAGMA key = "x'{hex}'"` → `sqlite_master` 읽기로 키 확인 → `temp_store = MEMORY`, `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`
  - 마이그레이션: `user_version`이 0이면 한 트랜잭션에서 `001_init.sql`을 실행하고 1로 바꾼다. 1보다 크면 `UnsupportedSchema`
- [ ] **Step 5: 통과 확인.** `cargo test storage` → 5 passed
- [ ] **Step 6: 앱에 연결.** `lib.rs`의 `setup`에서 `%LOCALAPPDATA%/ClipRefine`을 열고 `std::sync::Mutex<Storage>`로 `manage`한다. `locked_dir`이 있으면 `MessageBoxW`로 "이전 기록을 열 수 없어 따로 보관하고 새로 시작했습니다."와 폴더 경로를 알린다. 열기에 실패하면 원인을 알리고 앱을 끝낸다.
- [ ] **Step 7: 커밋.** `feat: open encrypted storage and preserve unreadable data`

### Task 4: 저장과 검색

**Files:**
- Create: `src-tauri/src/dto.rs`
- Modify: `src-tauri/src/lib.rs`(`pub mod dto;`), `src-tauri/src/core/storage.rs`

**Interfaces:**
- Produces:
  - `pub enum ContentType { PlainText, RichText, Url, CodeJson, Color, Timestamp, Image }`(serde `snake_case`, DB 문자열과 같음)
  - `pub struct ClipboardItemDto`: 명세서 6장의 필드와 `is_sensitive: bool`
  - `#[derive(Clone)] pub struct NewItem { content_hash: String, content_type: ContentType, raw_text: Option<String>, html_text: Option<String>, image_path: Option<String>, thumb_path: Option<String>, preview_snippet: String, metadata_json: String, has_refinement: bool, is_sensitive: bool, byte_size: i64, source_app_name: Option<String>, source_app_exe: Option<String> }`(모두 `pub`)
  - `pub struct StoredItem { pub id: i64, pub item: NewItem, pub is_pinned: bool, pub use_count: i64, pub created_at: i64, pub last_used_at: i64 }`
  - `pub enum Filter { All, Url, CodeJson, Color, Image, Pinned }`(serde `snake_case`)
  - `Storage::upsert(&self, item: &NewItem, now: i64) -> Result<i64, StorageError>`
  - `Storage::get(&self, id: i64) -> Result<Option<StoredItem>, StorageError>`
  - `Storage::query(&self, text: &str, filter: Filter, limit: u32, offset: u32) -> Result<Vec<ClipboardItemDto>, StorageError>`
  - `Storage::toggle_pin(&self, id: i64) -> Result<Option<bool>, StorageError>`(없는 항목은 `None`)

- [ ] **Step 1: 실패하는 테스트 작성.** 도우미 `open() -> (TempDir, Storage)`, `text(hash: &str, raw: &str) -> NewItem`(`PlainText`, `source_app_name = Some("Notepad")`), `found(&Storage, q: &str) -> Vec<i64>`(`Filter::All`, 50개)를 둔다.

```rust
#[test]
fn duplicate_hash_updates_the_existing_pinned_item() {
    let (_d, s) = open();
    let id = s.upsert(&text("h", "본문"), 1_000).unwrap();
    assert_eq!(s.toggle_pin(id).unwrap(), Some(true));
    assert_eq!(s.upsert(&text("h", "본문"), 2_000).unwrap(), id);
    let got = s.get(id).unwrap().unwrap();
    assert_eq!((got.created_at, got.last_used_at, got.use_count, got.is_pinned), (1_000, 2_000, 2, true));
    assert_eq!(found(&s, "").len(), 1);
}

#[test]
fn recopy_never_loses_html() {
    let (_d, s) = open();
    let mut html = text("h", "본문");
    html.html_text = Some("<b>본문</b>".into());
    let id = s.upsert(&text("h", "본문"), 1).unwrap();
    s.upsert(&html, 2).unwrap();
    s.upsert(&text("h", "본문"), 3).unwrap();
    assert_eq!(s.get(id).unwrap().unwrap().item.html_text.as_deref(), Some("<b>본문</b>"));
}

#[test]
fn searches_korean_with_two_and_three_letters() {
    let (_d, s) = open();
    let id = s.upsert(&text("a", "스마트 클립보드 정제기"), 1).unwrap();
    s.upsert(&text("b", "다른 내용"), 2).unwrap();
    for q in ["정제", "클립보", "보드 정", "  정제  "] { assert_eq!(found(&s, q), [id], "{q}"); }
    assert_eq!(found(&s, "없는말").len(), 0);
    assert_eq!(found(&s, "notepad").len(), 2);
}

#[test]
fn search_treats_symbols_literally() {
    let (_d, s) = open();
    let id = s.upsert(&text("a", r#"100% a_b "인용" C:\tmp x*y"#), 1).unwrap();
    s.upsert(&text("b", "100 axb 인용 Ctmp xzy"), 2).unwrap();
    for q in ["0%", "_b", r#"""#, r"\", "*y", "100%", "a_b", r#""인용""#, r"C:\tmp", "x*y"] {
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
    let ids = |f| s.query("", f, 50, 0).unwrap().iter().map(|i| i.id).collect::<Vec<_>>();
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
```

- [ ] **Step 2: 실패 확인.** `cargo test storage` → 새 타입과 메서드가 없어 컴파일 실패
- [ ] **Step 3: 구현.**
  - `upsert`: `INSERT ... ON CONFLICT(content_hash) DO UPDATE`로 `last_used_at`, `use_count`, `html_text = COALESCE(excluded.html_text, html_text)`만 바꾸고 `RETURNING id`
  - `query`: 앞뒤 공백을 뺀 글자 수(`chars().count()`)로 나눈다. 0자는 일반 목록, 1~2자는 `LIKE ... ESCAPE '\'`, 3자 이상은 `"`를 `""`로 바꾸고 큰따옴표로 감싼 `MATCH`를 쓴다. 정렬은 `is_pinned DESC, last_used_at DESC, id DESC`. 모든 값은 바인딩한다.
- [ ] **Step 4: 통과 확인.** `cargo test storage` → 11 passed
- [ ] **Step 5: 커밋.** `feat: store and search clipboard items`

### Task 5: 삭제와 보관 정리

**Files:**
- Modify: `src-tauri/src/core/storage.rs`

**Interfaces:**
- Produces(반환값은 지워진 항목의 `image_path`와 `thumb_path`이며, 실제 파일 삭제는 이미지 저장을 만드는 M2에서 연결한다):
  - `Storage::delete(&self, id: i64) -> Result<Vec<String>, StorageError>`
  - `Storage::clear_unpinned(&self) -> Result<Vec<String>, StorageError>`
  - `Storage::gc(&self, max_items: u32, retention_days: u32, now: i64) -> Result<Vec<String>, StorageError>`

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
const DAY: i64 = 86_400_000;

#[test]
fn gc_limits_count_without_counting_pinned_items() {
    let (_d, s) = open();
    let ids: Vec<i64> = (0..5).map(|n| s.upsert(&text(&n.to_string(), "본문"), n).unwrap()).collect();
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
    s.conn.execute_batch("INSERT INTO clipboard_fts(clipboard_fts, rank) VALUES ('integrity-check', 1)").unwrap();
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
```

- [ ] **Step 2: 실패 확인.** `cargo test storage` → 메서드가 없어 컴파일 실패
- [ ] **Step 3: 구현.** 세 메서드 모두 `DELETE ... RETURNING image_path, thumb_path`를 쓴다. `gc`의 기간 정리와 개수 정리는 한 문장의 `WHERE is_pinned = 0 AND (...)`로 합친다.
- [ ] **Step 4: M1 전체 확인.** `cargo test`와 `npm run build`를 동시에 실행한 뒤 `cargo clippy --all-targets -- -D warnings`를 실행한다. Expected: 테스트 18개 통과, 나머지는 종료 코드 0
- [ ] **Step 5: 실제 앱 확인.** 사용자 터미널에서 `npm run tauri dev`를 실행한다. Expected: 창이 열리고 `%LOCALAPPDATA%\ClipRefine`에 `cliprefine.db`와 `key.bin`이 생기며, 다시 실행해도 `locked-` 폴더가 생기지 않는다.
- [ ] **Step 6: 커밋.** `feat: delete items and enforce retention limits`

## M1에서 하지 않는 것

클립보드 감시, 유형 분류와 민감 감지, 이미지 파일 저장은 M2, 정제는 M3, 팝업과 트레이는 M4 이후에 별도 계획으로 만든다. 설정과 제외 앱 테이블은 지금 만들지만 읽고 쓰는 코드는 처음 필요한 마일스톤에서 추가한다.
