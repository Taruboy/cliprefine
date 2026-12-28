# CLAUDE_DEV_SPEC.md — ClipRefine (스마트 클립보드 정제기)

이 문서는 **ClipRefine**의 MVP 구현을 위한 단일 진실 공급원(Single Source of Truth)입니다. 구현 에이전트는 아래의 아키텍처, 데이터 스키마, IPC 계약, 마일스톤별 완료 조건(Acceptance Criteria)을 엄격히 준수하여 개발해야 합니다.

---

## 1. 프로젝트 개요 및 절대 제약 사항

* **목표:** Windows 10/11(x64) 환경에서 백그라운드에 상주하며 클립보드 기록을 영구 보관(SQLite)하고, 전역 단축키(`Alt + V`)로 2단 팝업을 띄워 **검색 → 정제 Diff 확인 → 자동 붙여넣기**를 키보드만으로 1\~2초 내에 완결하는 경량 데스크톱 유틸리티.
* **오프라인 단독 실행:** 어떠한 클립보드 데이터도 외부 네트워크로 전송하지 않습니다.
* **폴링(Polling) 금지:** 클립보드 감지는 반드시 Win32 `AddClipboardFormatListener` 이벤트 기반으로 구현합니다. 주기적 타이머 폴링은 금지합니다.
* **단일 정제 엔진:** 모든 유형 분류(Classifier), 정제(Refiner), Diff 계산 로직은 **Rust 백엔드**에만 구현합니다. 프론트엔드는 표시와 사용자 입력 전달만 담당합니다.
* **보안 최우선:** Windows 민감 클립보드 포맷이 감지되거나 제외 앱 목록에 속한 경우 메모리/DB에 일절 기록하지 않고 즉시 폐기합니다.

---

## 2. 기술 스택 및 핵심 의존성

### 2.1 Backend (`src-tauri/Cargo.toml`)

* **Framework:** `tauri = "2"`, `tauri-plugin-global-shortcut = "2"`, `tauri-plugin-autostart = "2"`
* **Windows OS API:** `windows = { version = "0.58", features = ["Win32_Foundation", "Win32_System_DataExchange", "Win32_System_Memory", "Win32_UI_WindowsAndMessaging", "Win32_UI_Input_KeyboardAndMouse", "Win32_System_Threading", "Win32_System_ProcessStatus"] }`
* **Database:** `rusqlite = { version = "0.32", features = ["bundled"] }` (FTS5 trigram 내장)
* **Parsing & Refining:** `serde`, `serde_json`, `url`, `regex`, `chrono`, `sha2`, `hex`, `base64`, `image`, `similar` (토큰 Diff 계산용)
* **Async / Concurrency:** `tokio` (필요 시), `parking_lot` 또는 `std::sync::{Arc, Mutex, atomic::AtomicBool}`

### 2.2 Frontend (`package.json`)

* **Core:** React 19, TypeScript (strict mode), Vite
* **Styling:** Tailwind CSS v4
* **State:** `zustand`
* **Icons:** `lucide-react`
* **Tauri API:** `@tauri-apps/api`, `@tauri-apps/plugin-global-shortcut`

---

## 3. 디렉토리 구조

```text
clip-refine/
├── src-tauri/
│   ├── migrations/
│   │   └── 001_init.sql
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs                 # Tauri Builder, 트레이, 전역 단축키, 창 초기화
│   │   ├── state.rs               # AppState (DB, 직전 HWND, 일시정지/자가무시 플래그)
│   │   ├── dto.rs                 # Frontend와 공유하는 Serde DTO 정의
│   │   ├── commands/
│   │   │   ├── mod.rs
│   │   │   ├── history.rs         # query_history, toggle_pin, delete_item, clear_history
│   │   │   ├── refine.rs          # get_item_preview
│   │   │   ├── paste.rs           # execute_paste, hide_popup
│   │   │   └── settings.rs        # get_settings, update_settings, toggle_pause
│   │   ├── core/
│   │   │   ├── mod.rs
│   │   │   ├── watcher.rs         # Win32 HWND_MESSAGE 전용 스레드 & 클립보드 리스너
│   │   │   ├── security.rs        # 민감 포맷 검사 & 활성 프로세스 exe 추출
│   │   │   ├── classifier.rs      # 우선순위 기반 유형 판별 & 메타데이터 추출
│   │   │   ├── refiner/
│   │   │   │   ├── mod.rs         # Refiner 레지스트리, 기본 정제, Diff 생성기
│   │   │   │   ├── url.rs
│   │   │   │   ├── text.rs
│   │   │   │   ├── json.rs
│   │   │   │   ├── color.rs
│   │   │   │   └── timestamp.rs
│   │   │   ├── paster.rs          # 클립보드 쓰기, 포커스 복원, SendInput(Ctrl+V)
│   │   │   └── storage.rs         # SQLite DAO, FTS5/LIKE 검색, 이미지/썸네일 GC
│   │   └── window.rs              # 활성 모니터 중앙 상단 배치, show/hide 제어
│   └── tauri.conf.json
├── src/
│   ├── main.tsx
│   ├── App.tsx
│   ├── index.css                  # 듀얼 테마 CSS 변수 토큰
│   ├── types/
│   │   └── ipc.ts                 # Rust dto.rs와 1:1 매핑
│   ├── store/
│   │   └── useClipboardStore.ts
│   ├── hooks/
│   │   ├── useKeyboardNav.ts
│   │   └── useTauriEvents.ts
│   └── components/
│       ├── SearchFilterBar.tsx
│       ├── HistoryList.tsx
│       ├── HistoryItemCard.tsx
│       ├── PreviewInspector.tsx
│       ├── DiffViewer.tsx
│       ├── ActionPalette.tsx
│       ├── ShortcutFooter.tsx
│       └── SettingsModal.tsx
└── package.json
```

---

## 4. 데이터베이스 스키마 및 스토리지 규칙

### 4.1 파일 경로

* DB 파일: `%LOCALAPPDATA%/ClipRefine/cliprefine.db`
* 이미지 디렉토리: `%LOCALAPPDATA%/ClipRefine/images/`
  * 원본: `images/{sha256}.png`
  * 썸네일(가로 최대 `240px`, 비율 유지): `images/thumb_{sha256}.webp` (또는 `.png`)
* 단일 항목 상한: 텍스트 `1MB`, 이미지 `10MB` 초과 시 수집 스킵.

### 4.2 DDL (`src-tauri/migrations/001_init.sql`)

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 3000;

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
```

### 4.3 검색 쿼리 분기 규칙

* 검색어(`query.trim()`)가 비어 있으면: `idx_items_list_order` 또는 `idx_items_type_order` 사용.
* 검색어가 **3글자 이상**이면: `clipboard_fts MATCH ?` 사용 (특수문자 이스케이프를 위해 큰따옴표 `"`로 감쌈).
* 검색어가 **1\~2글자**이면: `raw_text LIKE '%' || ? || '%' OR source_app_name LIKE '%' || ? || '%'` 폴백.

---

## 5. 핵심 비즈니스 로직 명세

### 5.1 보안 필터 (`core/security.rs`)

클립보드 변경 수신 시 아래 조건 중 하나라도 해당하면 즉시 수집을 중단합니다.

1. `state.is_paused == true`
2. 아래 Windows 클립보드 포맷 중 하나라도 존재:
   * `ExcludeClipboardContentFromMonitorProcessing`
   * `Clipboard Viewer Ignore`
   * `CanIncludeInClipboardHistory` (값이 `DWORD(0)`인 경우)
3. 현재 활성 창(`GetForegroundWindow`)의 프로세스 실행 파일명(`exe`)이 `excluded_apps` 테이블에 존재 (대소문자 무시).

### 5.2 유형 분류 우선순위 (`core/classifier.rs`)

1. `image`: 이미지 데이터(`CF_DIB` / `CF_BITMAP`)가 있고 텍스트가 없는 경우.
2. `color`: `trim()` 결과가 유효한 `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)`, `hsl(...)` 패턴.
3. `timestamp`: `trim()` 결과가 10자리 또는 13자리 순수 숫자이며, 변환 시 2000-01-01 \~ 2100-01-01 범위.
4. `url`: 단일 라인이며 `url::Url::parse` 성공 및 스킴이 `http` 또는 `https`.
5. `code_json`: `trim()` 결과가 `{` 또는 `[`로 시작하고 `serde_json::from_str::<serde_json::Value>` 성공.
6. `rich_text`: `CF_HTML` 포맷이 함께 존재하거나, 텍스트 내에 문장 종결 부호(`.!?`) 없이 단일 줄바꿈(`\n`)이 2회 이상 반복되는 PDF 복사 패턴 감지.
7. `plain_text`: 그 외 모든 텍스트.

### 5.3 정제 엔진 및 `Shift + Enter` 기본 매핑 (`core/refiner/`)

* **URL**
  * 기본 정제(`url_clean`): 쿼리 파라미터 중 `utm_*`, `fbclid`, `gclid`, `si`, `igshid`, `ref`, `mc_cid`, `mc_eid`, `yclid` 제거. 제거할 파라미터가 없으면 `has_refinement = 0`.
  * 추가 액션: `url_markdown` (`[host](cleaned_url)`), `url_decode` (퍼센트 디코딩).
* **rich_text**
  * 기본 정제(`text_unbreak`): HTML 서식 제거 + 단일 줄바꿈을 공백으로 병합(연속 빈 줄 `\n\n`은 문단 구분으로 유지).
  * 추가 액션: `text_plain` (순수 텍스트만 추출), `text_trim_blank_lines` (빈 줄 축소).
* **code_json**
  * 기본 정제(`json_pretty`): `serde_json::to_string_pretty` (2-space 들여쓰기).
  * 추가 액션: `json_minify` (한 줄 압축), `json_unescape` (이스케이프 해제).
* **color**
  * 기본 정제(`color_toggle_hex_rgb`): 입력이 HEX면 `rgb(r, g, b)`로, RGB/HSL이면 `#RRGGBB`로 변환.
  * 추가 액션: `color_hsl`, `color_hex_no_hash`.
* **timestamp**
  * 기본 정제(`ts_local`): 로컬 시간대 `YYYY-MM-DD HH:mm:ss`.
  * 추가 액션: `ts_iso_utc` (ISO 8601 UTC).
* **plain_text**
  * 기본 정제(`text_clean_ws`): 앞뒤 공백 제거 및 3회 이상 연속 개행을 2회로 축소.
  * 추가 액션: `text_upper`, `text_lower`, `text_camel_snake`, `text_base64_decode`.

### 5.4 자가 루프 방지 및 자동 붙여넣기 (`core/paster.rs`)

1. `execute_paste` 호출 시 최종 문자열(또는 이미지)의 SHA-256 해시를 `state.ignore_next_hash`에 `(hash, Instant::now())`로 저장.
2. 시스템 클립보드에 결과 기록 (`OpenClipboard` 실패 시 20ms 간격 최대 5회 재시도).
3. `CopyOnly` 모드가 아니면:
   * 팝업 창 `hide()`.
   * 저장해 둔 직전 `HWND`로 포커스 복원 대기 (`40ms`, 설정값 `paste_delay_ms` 사용).
   * `GetAsyncKeyState`로 `VK_MENU`(Alt), `VK_SHIFT`, `VK_CONTROL`이 눌려 있으면 `KEYEVENTF_KEYUP` 선행 전송.
   * `SendInput`으로 `Ctrl Down → V Down → V Up → Ctrl Up` 전송.
   * 직전 `HWND`가 무효하거나 UIPI(관리자 권한 창)로 인해 입력이 차단되어도 에러를 던지지 않고 정상 종료(클립보드 복사 상태 유지).

---

## 6. IPC 계약 (`src-tauri/src/dto.rs` ↔ `src/types/ipc.ts`)

```typescript
export type ContentType =
  | 'plain_text'
  | 'rich_text'
  | 'url'
  | 'code_json'
  | 'color'
  | 'timestamp'
  | 'image';

export type PasteMode =
  | { type: 'Raw' }
  | { type: 'SmartDefault' }
  | { type: 'PlainText' }
  | { type: 'CopyOnly' }
  | { type: 'Action'; action_id: string };

export interface ClipboardItemDto {
  id: number;
  content_type: ContentType;
  preview_snippet: string;
  thumb_path: string | null;
  metadata_json: string;
  has_refinement: boolean;
  source_app_name: string | null;
  source_app_exe: string | null;
  is_pinned: boolean;
  last_used_at: number;
}

export interface DiffSegment {
  kind: 'equal' | 'delete' | 'insert';
  text: string;
}

export interface RefineActionDto {
  id: string;
  label: string;
  is_default: boolean;
}

export interface ItemPreviewDto {
  id: number;
  content_type: ContentType;
  raw_text: string | null;
  image_path: string | null;
  default_refined_text: string | null;
  diff_segments: DiffSegment[];
  actions: RefineActionDto[];
}

export interface AppSettingsDto {
  shortcut: string;           // 기본: "Alt+V"
  theme: 'system' | 'light' | 'dark';
  max_items: number;          // 기본: 1000
  retention_days: number;     // 기본: 30
  paste_delay_ms: number;     // 기본: 40
  autostart: boolean;
  excluded_apps: string[];
}
```

* **Commands:** `query_history`, `get_item_preview`, `execute_paste`, `toggle_pin`, `delete_item`, `clear_history`, `toggle_pause`, `hide_popup`, `get_settings`, `update_settings`
* **Events (Rust → FE):** `clipboard:updated`, `popup:shown`, `watcher:pause-changed`

---

## 7. UI/UX 및 단축키 명세

### 7.1 창 스펙

* 크기: `680 × 460px` (인스펙터 접힘 시 `380 × 460px`), `decorations: false`, `transparent: true`, `alwaysOnTop: true`, `skipTaskbar: true`, `resizable: false`.
* 위치: 호출 시 현재 활성 모니터의 가로 중앙, 세로 상단 약 `23%` 지점.
* 포커스 이탈(`onBlur`): 자동으로 `hide_popup` 호출 (설정 모달이 열려 있을 때는 예외).

### 7.2 레이아웃 및 테마 토큰

* **Light (Warm Off-White):** 배경 `#FAF9F6`, 선택 카드 `#FFFFFF`, 경계선 `#E6E4DD`, 본문 `#1E1E1C`, 보조 `#6E6C65`.
* **Dark (Slate):** 배경 `#18181B`, 선택 카드 `#27272A`, 경계선 `#3F3F46`, 본문 `#F4F4F5`, 보조 `#A1A1AA`.
* **Diff 색상:** 삭제(`delete`)는 연한 빨간 배경 + 취소선(`line-through`), 추가(`insert`)는 연한 초록 배경.

### 7.3 키보드 단축키 (필수 구현)

* **검색창 상시 포커스:** `↑`/`↓` (`Ctrl+P`/`N`)는 리스트 이동, `←`/`→`는 검색어 커서 이동.
* **필터:** `Ctrl+1`\~`6` (`전체`, `URL`, `코드/JSON`, `색상`, `이미지`, `고정`).
* **실행:** `Enter`(원본), `Shift+Enter`(기본 정제), `Ctrl+Enter`(순수 텍스트), `Ctrl+C`(복사만), `Alt+1`\~`9`(상위 항목 즉시 원본 붙여넣기, `Alt` 누름 유지 시 번호 오버레이).
* **관리:** `Tab` 또는 `Ctrl+K`(액션 팔레트 토글), `Ctrl+\`(인스펙터 접기/펼치기), `Ctrl+D`(고정 토글), `Delete`(항목 삭제).
* **단계적 `Esc`:** (1) 액션 팔레트 닫기 → (2) 검색어/필터 초기화 → (3) 팝업 숨김.

---

## 8. 단계별 개발 마일스톤 및 완료 조건 (DoD)

구현 에이전트는 반드시 **M1 → M6 순서**대로 진행하며, 각 마일스톤의 완료 조건을 통과한 뒤 다음 단계로 넘어갑니다.

### Milestone 1: 프로젝트 부트스트랩 & SQLite 스토리지 구축

* **작업:** Tauri v2(React + TS + Tailwind v4) 프로젝트 생성, `001_init.sql` 마이그레이션 실행, `storage.rs` CRUD 및 FTS5/LIKE 검색 쿼리 구현.
* **완료 조건 (DoD):**
  * `cargo test`로 항목 삽입, 중복 해시 `last_used_at` 갱신, 한글 2글자(LIKE) 및 3글자 이상(FTS5) 검색, 고정 항목 제외 보관 개수 정리(GC) 단위 테스트가 모두 통과한다.

### Milestone 2: Win32 클립보드 감시 & 보안 필터링

* **작업:** `core/watcher.rs` 전용 메시지 창 스레드(`AddClipboardFormatListener`), `core/security.rs`(민감 포맷 및 제외 앱 검사), `core/classifier.rs` 구현.
* **완료 조건 (DoD):**
  * 백그라운드 실행 상태에서 텍스트·URL·JSON·색상·타임스탬프·스크린샷 복사 시 DB에 올바른 `content_type`과 `metadata_json`으로 저장된다.
  * 제외 앱 목록에 `notepad.exe`를 넣고 메모장에서 복사 시 DB에 저장되지 않는다.
  * 유휴 상태에서 CPU 점유율이 사실상 0%를 유지한다.

### Milestone 3: 정제 엔진(Refiner) & Diff 생성기

* **작업:** `core/refiner/` 하위 5개 모듈(`url`, `text`, `json`, `color`, `timestamp`) 및 `similar` 기반 `DiffSegment` 생성기, `get_item_preview` IPC 커맨드 구현.
* **완료 조건 (DoD):**
  * `https://example.com/a?utm_source=x&id=1` 입력 시 `https://example.com/a?id=1`로 정제되며 `diff_segments`에 `utm_source=x&` 삭제 세그먼트가 정확히 포함된다.
  * 6개 유형의 기본 정제 및 추가 액션 단위 테스트가 모두 통과한다.

### Milestone 4: 전역 단축키, 창 제어 & 자동 붙여넣기

* **작업:** `Alt + V` 전역 단축키 등록, `window.rs`(활성 모니터 중앙 상단 배치 및 직전 `HWND` 저장), `core/paster.rs`(자가 루프 방지 + 수식 키 해제 + `SendInput` `Ctrl + V`), 시스템 트레이 메뉴 구현.
* **완료 조건 (DoD):**
  * 메모장·브라우저 등 외부 앱에서 `Alt + V` 호출 후 항목 선택 시 팝업이 닫히고 1초 이내에 외부 앱에 자동 붙여넣기된다.
  * 자동 붙여넣기 직후 동일 항목이 히스토리에 중복으로 새로 쌓이지 않는다.

### Milestone 5: 2단 팝업 UI & 키보드 완결 UX

* **작업:** `SearchFilterBar`, `HistoryList`, `PreviewInspector`, `DiffViewer`, `ActionPalette`, `ShortcutFooter`, `useKeyboardNav` 훅, 라이트/다크 듀얼 테마 구현.
* **완료 조건 (DoD):**
  * 마우스 클릭 없이 `Alt + V` → 타이핑 검색 → `↓` 이동 → Diff 확인 → `Shift + Enter` 정제 붙여넣기 전체 흐름이 끊김 없이 동작한다.
  * 단계적 `Esc`, `Ctrl + \`, `Ctrl + 1~6`, `Alt + 1~9` 오버레이, `Tab` 액션 팔레트가 명세대로 동작한다.

### Milestone 6: 설정 모달, 정리 및 패키징 검증

* **작업:** `SettingsModal`(단축키 변경, 테마, 보관 개수/기간, 제외 앱 관리, 자동 실행 토글) 구현, 이미지 삭제 시 디스크 파일 GC 검증, 최종 빌드.
* **완료 조건 (DoD):**
  * `npm run tauri build`가 경고/에러 없이 Windows 인스톨러(`.msi` 또는 `.exe`)를 생성한다.
  * 설정 변경 후 앱을 재시작해도 설정값이 유지된다.

---

## 9. 구현 에이전트 코딩 컨벤션

* Rust에서 `unwrap()`은 테스트 코드 외 프로덕션 경로에서 사용 금지(`?` 연산자 또는 명시적 에러 로깅 후 안전 폴백).
* 모든 Tauri 커맨드는 `Result<T, String>`을 반환하며, 프론트엔드에서는 에러 발생 시 앱이 크래시되지 않도록 안전하게 처리.
* Win32 핸들(`HWND`, `HGLOBAL`, `OpenClipboard`)은 반드시 RAII 가드(Drop trait)로 감싸 리소스 누수 및 클립보드 잠금 고착을 방지.