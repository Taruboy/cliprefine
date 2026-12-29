# M6: 설정 화면과 설치 파일 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 단축키, 테마, 보관, 제외 앱, 자동 실행을 앱 안에서 바꿀 수 있게 하고, 설치 파일로 설치해 쓰는 완성된 앱을 만든다.

**Architecture:** 설정은 암호화 DB의 `app_settings`에 JSON 한 줄로 저장하고 `AppState`가 메모리에 하나 들고 있다. 바꾸는 일은 명령 `update_settings` 하나가 순서대로 처리하고, 실패하면 이전 상태로 남는다. 설정 화면은 새 창을 만들지 않고 팝업 창 안에서 목록 대신 보여 준다.

**Tech Stack:** M5와 같음. 추가: `tauri-plugin-autostart` 2(명세서 2.1). 설치 파일은 Tauri의 NSIS 번들러

**Spec:** [설계 보완 문서](../specs/2026-12-28-cliprefine-design.md)(우선), [개발 명세서](../../cliprefine-spec.md) 5.1, 6, 7.1, 8장 M6

## 화면 배치

```text
┌──────────────────────────────────────────────────────────────┐
│ 설정                                                Esc 닫기  │
├──────────────────────────────────────────────────────────────┤
│ 여는 단축키       [Alt        ▾] + [V ▾]                       │
│ 테마              [Windows 설정 따르기 ▾]                      │
│ 보관 개수         [1,000개 ▾]                                  │
│ 보관 기간         [30일 ▾]      고정한 항목은 계속 보관합니다.   │
│ 붙여넣기 대기     [짧게 ▾]      붙여넣기가 빠지면 늘리세요.      │
│ 자동 실행         [✓] Windows를 켤 때 함께 시작                 │ 스크롤
│ 저장하지 않을 앱  [KeePass.exe      ] [추가]                    │
│                   keepass.exe ✕   notepad.exe ✕               │
│ 기록              [기록 모두 지우기]  고정한 항목은 남습니다.    │
├──────────────────────────────────────────────────────────────┤
│ 저장했습니다.                                         [저장]   │
└──────────────────────────────────────────────────────────────┘
```

한 줄로 쌓기 때문에 접은 창(380px)에서도 같은 배치를 쓴다.

## 이 계획에서 정한 것

| 항목 | 결정 | 이유 |
|---|---|---|
| 화면 형태 | 명세서의 `SettingsModal` 대신 목록 자리를 모두 쓰는 `SettingsView`로 만든다. | 팝업이 작아서 겹쳐 띄우면 좁고, 뒤에 있는 목록의 단축키까지 막아야 한다. |
| 저장 방법 | `저장`을 눌러야 적용한다. `Esc`로 닫으면 바꾸던 내용을 버린다. | 선택 상자는 화살표만 눌러도 값이 바뀐다. 바로 적용하면 보관 개수가 줄면서 기록이 지워질 수 있다. |
| 보관을 줄일 때 | 지워질 항목 수를 알려 주고 한 번 더 눌러야 저장한다. | 지운 기록은 되돌릴 수 없다. |
| 보관 선택지 | 개수 100, 500, 1,000, 2,000개. 기간 7, 30, 90, 365일 | 목록이 한 번에 보여 줄 수 있는 최대가 2,000개다(M5). |
| 단축키 고르기 | `Alt`, `Ctrl+Alt`, `Ctrl+Shift` 중 하나와 `A`~`Z` 중 하나를 고른다. | 키를 직접 눌러 입력받으면 이미 쓰이는 단축키는 앱에 도착하지 않고, 지금 단축키를 누르면 팝업이 닫힌다. 숫자는 `Alt+1`~`9`와 겹친다. |
| 다른 앱이 쓰는 단축키 | 새 단축키를 먼저 등록해 보고, 실패하면 아무것도 바꾸지 않는다. | 단축키가 하나도 없는 상태가 되면 안 된다. |
| 제외 앱 고르기 | 최근에 복사한 앱을 제안하고 직접 입력할 수도 있다. 전체 경로나 `.exe` 없는 이름도 받는다. | 실행 파일 이름을 외우는 사람은 드물다. |
| 프로그램을 알 수 없을 때 | 제외 목록이 비어 있지 않으면 저장하지 않는다. 클립보드 주인이 없으면 활성 창으로 판단한다. | 제외한 앱일 수도 있다. 주인 없는 복사는 흔해서 모두 버리면 기록을 잃는다. |
| 기록 모두 지우기 | 고정한 항목은 남긴다. 한 번 더 눌러야 지우고, 두 번 클릭은 한 번으로 본다. | 고정은 계속 보관하겠다는 뜻이다. |
| 설정이 열려 있을 때 | 다른 창을 눌러도 팝업이 닫히지 않는다(명세서 7.1). 단축키로 다시 부르면 목록으로 시작한다. | 앱 이름을 확인하러 다녀올 수 있어야 한다. |
| 자동 실행 상태 | DB에 저장하지 않고 Windows에 등록된 상태를 그대로 보여 준다. | 작업 관리자에서 끈 것과 어긋나지 않는다. |
| 자동 실행으로 시작할 때 | 팝업을 띄우지 않고 트레이에만 뜬다. | 로그인할 때마다 창이 뜨면 방해된다. |
| 설치 형식 | NSIS `.exe` 하나만 만든다. 현재 사용자에게만 설치한다. | 관리자 권한이 필요 없다. 두 형식을 함께 쓰면 같은 앱이 두 번 설치될 수 있다. |
| 설치 폴더 | 기본값 `%LOCALAPPDATA%\ClipRefine`을 그대로 쓴다. 기록 폴더와 같다. | 제거 프로그램은 자기가 설치한 파일만 지우므로 기록이 남는다. |
| 제거할 때의 기록 | `애플리케이션 데이터 삭제하기`를 켜면 기록도 지운다. | 기본 제거 프로그램은 `io.cliprefine.desktop` 폴더만 지운다. 그대로 두면 지웠다고 생각한 기록이 남는다. |
| 아이콘 | 새로 만든다. 초록 바탕(`#1D5B2A`)에 흰 클립보드 | 지금은 Tauri 기본 로고다. 바탕색이 있으면 밝은 작업 표시줄과 어두운 작업 표시줄에서 모두 보인다. |

## Global Constraints

- 어떠한 클립보드 데이터도 외부로 보내지 않는다. 클립보드 내용을 로그, 오류 메시지, `Debug` 출력에 넣지 않는다.
- 자동 테스트는 사용자의 실제 클립보드, 기록, 레지스트리를 쓰지 않는다. 자동 실행과 실제 단축키 등록은 사용자가 직접 확인한다.
- 모든 명령은 `Result<T, String>`을 돌려준다. 테스트 밖에서 `unwrap()` 금지.
- 기본값: 단축키 `Alt+V`, 테마 `system`, 1,000개, 30일, 40ms, 자동 실행 꺼짐
- 설정 값의 검사는 Rust에서 한다. 화면의 선택지는 편의일 뿐이다.
- 화면 문구는 `합니다`체로 쓰고, 색은 `index.css`의 토큰만 쓴다.
- Cargo 명령은 `src-tauri`에서 실행한다. 실행 중인 ClipRefine은 먼저 닫는다. git 상태 조회에는 `GIT_OPTIONAL_LOCKS=0`을 쓴다.
- 설치 파일을 실행하거나 앱을 제거하는 일은 사용자만 한다.

## Review Focus

1. 다른 프로그램이 쓰는 단축키로 바꿀 때: 오류를 알려 주고 이전 단축키가 계속 동작한다. (Task 3)
2. 저장된 설정이 깨졌거나 범위를 벗어났을 때(예: 보관 0개): 기본값으로 시작하고 기록을 지우지 않는다. (Task 1)
3. 제외 앱에 `C:\Program Files\KeePass\KeePass.exe`나 `KeePass`를 넣거나, `추가`를 누르지 않고 바로 저장할 때: 모두 제외된다. (Task 2, Task 4)
4. `기록 모두 지우기`를 두 번 클릭할 때: 지워지지 않는다. (Task 4)
5. 원문을 보던 중에 설정을 열었다가 돌아올 때: 원문이 다시 가려져 있다. (Task 4)

---

### Task 1: 설정 저장과 보관 규칙

**Files:**
- Modify: `src-tauri/src/dto.rs`, `src-tauri/src/core/storage.rs`, `src-tauri/src/state.rs`

**Interfaces:**
- Consumes: `Storage::{gc, clear_unpinned, set_excluded_apps}`, `ImageStore::remove`
- Produces:

```rust
// dto.rs
#[serde(rename_all = "snake_case")]
pub enum Theme { System, Light, Dark }
#[serde(default)]
pub struct Settings { pub shortcut: String, pub theme: Theme, pub max_items: u32, pub retention_days: u32, pub paste_delay_ms: u32 }
impl Settings { pub fn is_valid(&self) -> bool }
pub struct AppSettingsDto { #[serde(flatten)] pub settings: Settings, pub autostart: bool, pub excluded_apps: Vec<String> }

// storage.rs
pub fn value<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>>  // 읽을 수 없는 JSON은 None
pub fn set_value(&self, key: &str, value: &impl Serialize, now: i64) -> Result<()>
pub fn save_settings(&mut self, settings: &Settings, excluded_apps: &[String], now: i64) -> Result<()>  // 트랜잭션 하나
pub fn count_expired(&self, max_items: u32, retention_days: u32, now: i64) -> Result<u32>

// state.rs
pub fn settings(&self) -> Settings
pub fn change_settings(&self, settings: Settings, excluded_apps: &[String], now: i64) -> Result<(), StorageError>
pub fn clear(&self) -> Result<(), StorageError>
```

- [ ] **Step 1: 실패하는 테스트.**
  - `dto.rs` `settings_outside_the_limits_are_refused`: `is_valid`는 기본값에서 참이고, `max_items` 99와 2001, `retention_days` 0과 366, `paste_delay_ms` 1001에서 거짓이다. 단축키는 Task 3에서 검사한다.
  - `state.rs` `settings_survive_a_restart`: 기본값에서 `theme: Dark`, `max_items: 500`만 바꾼 설정과 제외 앱 `["keepass.exe"]`를 `change_settings`로 저장하고 같은 폴더를 다시 열면 `settings()`와 `excluded_apps()`가 같다.
  - `state.rs` `broken_settings_never_cost_history`: 항목 3개를 저장하고 `app_settings`의 `settings` 값을 `{"max_items":0}`으로 바꾼 뒤 다시 연다. JSON이 아닌 글자로 바꾼 뒤에도 다시 연다. 두 번 모두 `settings() == Settings::default()`이고 항목 3개가 남는다.
  - `state.rs` `lower_limits_remove_items_with_their_image_files`: 가장 오래된 이미지 항목 1개와 글 100개를 저장하면 `count_expired(100, 30, now)`는 1이고 아무것도 지우지 않는다. `max_items: 100`으로 바꾸면 이미지 항목과 원본, 썸네일 파일이 사라진다.
  - `state.rs` `clearing_keeps_pinned_items_and_their_images`: 고정한 이미지, 고정 안 한 이미지, 글이 있을 때 `clear()` 뒤에는 고정한 이미지의 항목과 파일 두 개만 남는다.
- [ ] **Step 2: 실패 확인.** `cargo test --lib` → `Settings`가 없다는 컴파일 오류
- [ ] **Step 3: 구현.**
  - `app_settings`의 키는 `settings`다. `AppState::open`은 **첫 `prune`보다 먼저** 설정을 읽는다. 읽은 값이 `is_valid`가 아니면 기본값을 쓴다.
  - `gc`와 `count_expired`는 같은 조건 문자열을 쓴다. `MAX_ITEMS`와 `RETENTION_DAYS` 상수는 `Settings::default`로 옮긴다.
  - `change_settings`는 저장소 잠금을 쥔 채 저장, 메모리 교체, `prune` 순서로 한다. `prune` 실패는 기록만 남기고 성공으로 본다. 설정은 이미 저장됐고 다음 복사 때 다시 지운다.
  - `delete`, `clear`, `prune`의 파일 삭제 부분을 함수 하나로 합친다.
- [ ] **Step 4: 통과 확인.** `cargo test` → 모두 통과
- [ ] **Step 5: 커밋.** `feat: keep settings and apply them to the history`

### Task 2: 제외 앱 규칙

**Files:**
- Modify: `src-tauri/src/core/security.rs`, `src-tauri/src/core/watcher.rs`, `src-tauri/src/core/storage.rs`

**Interfaces:**
- Consumes: `Storage::excluded_apps`
- Produces:
  - `security::allows_capture(state: &AppState, apps: &[Option<String>]) -> bool`: `apps`는 실제로 있는 창만 담는다. `None`은 창은 있는데 이름을 알 수 없다는 뜻이다.
  - `security::program_name(input: &str) -> Option<String>`
  - `Storage::source_apps(&self) -> Result<Vec<String>>`: 최근에 복사한 앱부터 최대 50개, 대소문자만 다른 이름은 하나로

- [ ] **Step 1: 실패하는 테스트.**
  - `security.rs`의 기존 테스트에서 `None`이 들어간 세 줄을 아래로 바꾼다. 일시정지 확인은 `[code.exe]`로 한다.

```rust
// 제외 목록이 비어 있을 때
assert!(allows_capture(&state, &[]) && allows_capture(&state, &[None]));
// 제외 목록이 ["KeePass.exe"]일 때
assert!(allows_capture(&state, &[app("code.exe")]));
assert!(!allows_capture(&state, &[app("code.exe"), None]));
assert!(!allows_capture(&state, &[]));
```

  - `security.rs` `program_names_are_taken_from_what_people_enter`: `KeePass` → `KeePass.exe`, `" keepass.exe "` → `keepass.exe`, `"C:\Program Files\KeePass\KeePass.exe"`(큰따옴표 포함) → `KeePass.exe`, `C:/a/b.EXE` → `b.EXE`, 빈 글자와 `C:\a\` → `None`
  - `storage.rs` `suggests_the_apps_copied_from_most_recently`: `a.exe`(1), `b.exe`(2), `A.EXE`(3), 앱 없음(4) 순서로 저장하면 결과는 두 개이고 첫째는 대소문자 구분 없이 `a.exe`, 둘째는 `b.exe`다.
- [ ] **Step 2: 실패 확인.** `cargo test --lib` → 새 함수가 없다는 컴파일 오류
- [ ] **Step 3: 구현.** `watcher::read`는 `GetClipboardOwner`와 `GetForegroundWindow`가 돌려준 창 중 유효한 것만 모아 `allows_capture`에 넘긴다. 저장하는 원래 앱은 지금처럼 주인이 먼저, 없으면 활성 창이다. 제외 목록을 읽지 못하면 저장하지 않는다.
- [ ] **Step 4: 통과 확인.** `cargo test` → 단위 테스트와 통합 테스트(`tests/capture.rs`) 모두 통과
- [ ] **Step 5: 커밋.** `feat: refuse copies from unknown programs when apps are excluded`

### Task 3: 설정 명령과 앱에 반영하기

**Files:**
- Create: `src-tauri/src/shortcut.rs`
- Modify: `src-tauri/Cargo.toml`, `src-tauri/src/{lib,tray,window}.rs`, `src-tauri/src/commands/{history,paste,settings}.rs`

**Interfaces:**
- Consumes: Task 1의 `AppState::{settings, change_settings, clear}`, `Storage::{value, set_value, count_expired}`, Task 2의 `program_name`, `source_apps`
- Produces:
  - 명령 `get_settings() -> AppSettingsDto`, `update_settings(settings: AppSettingsDto) -> ()`, `count_expired(max_items: u32, retention_days: u32) -> u32`, `list_source_apps() -> Vec<String>`, `clear_history() -> ()`, `get_compact() -> bool`, `keep_open(keep: bool) -> ()`
  - 이벤트 `settings:shown`(값 없음)
  - `shortcut::parse(text: &str) -> Option<Shortcut>`, `shortcut::register(app: &AppHandle, text: &str) -> Result<(), String>`
  - `Popup::{keep_open(&self, keep: bool), stays_open(&self) -> bool}`

- [ ] **Step 1: 실패하는 테스트.**
  - `shortcut.rs` `only_offered_shortcuts_are_accepted`: `Alt+V`, `Ctrl+Alt+Z`, `Ctrl+Shift+A`는 `Some`. `V`, `Ctrl+C`, `Alt+3`, `Alt+Shift+V`, `Super+V`, `Alt+F4`, 빈 글자는 `None`
  - `window.rs` `a_new_session_does_not_stay_open`: `keep_open(true)` 뒤에 `start`나 `end`를 부르면 `stays_open()`은 거짓이다.
  - `lib.rs` `starts_hidden_only_when_windows_starts_it`: `is_autostart(["cliprefine.exe", "--hidden"])`은 참, `["cliprefine.exe"]`는 거짓
- [ ] **Step 2: 실패 확인.** `cargo test --lib` → 새 함수가 없다는 컴파일 오류
- [ ] **Step 3: 구현.** `cargo add tauri-plugin-autostart@2`로 추가하고 인자는 `--hidden`으로 등록한다. Rust에서만 부르므로 프론트엔드 권한은 추가하지 않는다.
  - `update_settings`의 순서:
    1. `is_valid`와 `shortcut::parse`를 검사한다. 틀리면 `설정 값이 올바르지 않습니다.` 제외 앱은 `program_name`으로 정리한다. 이름을 찾을 수 없는 입력이 있으면 `'{입력}'에서 프로그램 이름을 찾을 수 없습니다.`로 끝낸다. 말없이 빼면 제외됐다고 오해한다.
    2. 새 단축키가 등록돼 있지 않으면 등록한다. 실패하면 `다른 프로그램이 {단축키}를 쓰고 있습니다. 다른 단축키를 골라 주세요.`로 끝낸다. 시작할 때 등록에 실패한 단축키를 같은 값으로 다시 저장해도 여기서 다시 시도한다.
    3. `change_settings`로 저장한다. 실패하면 2에서 등록한 것을 해제하고 끝낸다.
    4. 이전 단축키가 다르면 해제한다. 테마를 바꾸고 `clipboard:updated`를 보낸다.
    5. 자동 실행이 지금 상태와 다르면 바꾼다. 실패하면 `다른 설정은 저장했지만 자동 실행을 바꾸지 못했습니다. {이유}`
  - `clear_history`는 `AppState::clear`를 부른 뒤 `clipboard:updated`를 보낸다.
  - 명령은 `#[tauri::command(async)]`다. 단축키 플러그인은 메인 스레드의 답을 기다리므로 메인 스레드에서 부르면 멈춘다. `keep_open`만 순서가 바뀌지 않게 동기 명령으로 둔다.
  - 테마는 `window.set_theme(Some(Theme::Dark) | Some(Theme::Light) | None)`으로 바꾼다. 이 호출이 WebView2의 `prefers-color-scheme`까지 바꾸므로 CSS는 그대로 둔다. 시작할 때는 팝업을 처음 띄우기 전에 적용한다.
  - 시작할 때 저장된 단축키를 `shortcut::parse`가 받지 않으면 `Alt+V`를 쓴다.
  - `Popup`에 `keeps_open: AtomicBool`을 둔다. `Focused(false)`이고 팝업이 앞에 있지 않아도 이 값이 참이면 숨기지 않는다. `Popup::start`가 항상 거짓으로 되돌린다.
  - 접은 상태는 `set_compact`가 `app_settings`의 `compact`에 저장하고 시작할 때 `Popup`에 되돌린다. 저장에 실패해도 창은 접는다.
  - `execute_paste`는 `PASTE_DELAY` 대신 `settings().paste_delay_ms`를 쓴다.
  - 트레이 메뉴는 `열기`, `설정`, `수집 일시정지`, 구분선, `종료` 순서다. `설정`은 팝업을 연 뒤 `settings:shown`을 보낸다.
  - `--hidden`으로 시작하면 팝업을 띄우지 않는다. 두 번째 실행의 인자에 `--hidden`이 있으면 팝업을 열지 않는다. 단축키 등록 실패 경고는 실제 단축키를 보여 주고 끝에 `설정에서 단축키를 바꿀 수 있습니다.`를 붙인다.
- [ ] **Step 4: 통과 확인.** `cargo test`와 `cargo clippy --all-targets -- -D warnings` → 통과
- [ ] **Step 5: 커밋.** `feat: change settings while the app is running`

### Task 4: 설정 화면

**Files:**
- Create: `src/components/SettingsView.tsx`, `src/components/SettingsView.test.tsx`
- Modify: `src/App.tsx`, `src/types/ipc.ts`, `src/store/useClipboardStore.ts`(+test), `src/hooks/useKeyboardNav.ts`(+test), `src/hooks/useTauriEvents.ts`, `src/components/ShortcutFooter.tsx`, `src/App.test.tsx`

**Interfaces:**
- Consumes: Task 3의 명령과 `settings:shown`. `count_expired`의 인자는 화면에서 `maxItems`, `retentionDays`로 보낸다(Tauri가 바꿔 준다).
- Produces: `ipc.ts`의 `Theme`, `AppSettingsDto`(명세서 6장과 같음), 스토어의 `isSettingsOpen: boolean`, `openSettings()`, `closeSettings()`

- [ ] **Step 1: 실패하는 테스트.**
  - 스토어 `opening the settings hides a revealed original`: 원문을 보는 중에 `openSettings()`를 부르면 `isRevealed`가 꺼지고 팔레트가 닫히며 `keep_open`이 `{ keep: true }`로 불린다. `closeSettings()`는 `{ keep: false }`로 부른다. `reset()`은 `isSettingsOpen`을 거짓으로 돌린다.
  - 키보드 표에 `Ctrl+,`(`code: "Comma"`) → `openSettings`를 추가한다.
  - `App.test.tsx` `settings replace the list and give it back`: `settings:shown` → `설정` 제목이 보이고 검색창이 없다. 이때 `Delete`와 `Enter`를 눌러도 `delete_item`과 `execute_paste`가 불리지 않는다. `Esc` → 검색창이 돌아와 포커스를 가진다. `hide_popup`은 불리지 않는다.
  - `App.test.tsx` `starts folded when it was folded last time`: `get_compact`가 `true`면 미리보기 칸이 없다.
  - `SettingsView.test.tsx`:
    - `saves what was changed`: 단축키 `Ctrl+Shift`와 `C`, 테마 `어둡게`, 자동 실행을 고르고 저장하면 `update_settings`의 인자가 `{ settings: { shortcut: "Ctrl+Shift+C", theme: "dark", max_items: 1000, retention_days: 30, paste_delay_ms: 40, autostart: true, excluded_apps: [] } }`이고 `저장했습니다.`가 보인다.
    - `asks before lower limits remove history`: 보관 개수를 100으로 줄이고 `count_expired`가 12이면 첫 저장은 `update_settings`를 부르지 않고 `저장하면 오래된 항목 12개가 지워집니다. 한 번 더 누르면 저장합니다.`를 보여 준다. 다시 누르면 저장한다. 사이에 다른 값을 바꾸면 다시 묻는다. 0이거나 보관을 줄이지 않았으면 묻지 않는다.
    - `an app that was typed but not added is saved too`: 입력란에 `KeePass`만 적고 저장하면 `excluded_apps: ["KeePass"]`다. 입력란에서 `Enter`를 누르면 저장하지 않고 목록에 추가한다. 대소문자만 다른 이름은 두 번 들어가지 않는다.
    - `a double click never clears the history`: `기록 모두 지우기`를 `detail: 1`, `detail: 2`로 이어 누르면 `clear_history`가 불리지 않는다. `detail: 1`로 다시 누르면 불리고 `기록을 지웠습니다.`가 보인다.
    - `keeps what was entered when saving fails`: 명령이 실패하면 `role="alert"`로 이유가 보이고 고른 값이 그대로다.
- [ ] **Step 2: 실패 확인.** `npm test` → 새 테스트가 실패한다.
- [ ] **Step 3: 구현.**
  - `App`은 `useTauriEvents`를 부르고 `isSettingsOpen`에 따라 `SettingsView`나 기존 팝업을 그린다. 기존 팝업 부분은 `App.tsx` 안의 `Popup` 컴포넌트로 옮기고 `useKeyboardNav`도 거기서 부른다. 설정이 열려 있으면 목록 단축키가 모두 꺼진다. 입력란 밖의 오른쪽 클릭 메뉴는 두 화면 모두에서 막는다.
  - `SettingsView`는 `<form>` 하나다. 열릴 때 `get_settings`와 `list_source_apps`를 읽고, 읽기 전에는 `저장`을 누를 수 없다. 편집 중인 값은 컴포넌트 안에만 둔다. 저장에 성공하면 `get_settings`를 다시 읽어 정리된 앱 이름을 보여 준다. 첫 선택 상자가 포커스를 받는다.
  - 기본 요소를 쓴다: `<select>`, `<input type="checkbox">`, 앱 제안은 `<input list>`와 `<datalist>`. 모든 입력에 `<label>`을 연결하고 `Tab`으로 옮겨 다닐 수 있다. 포커스 테두리가 보이게 한다.
  - 붙여넣기 대기는 `짧게`(40ms), `보통`(100ms), `길게`(200ms)다.
  - 제외 앱 아래에 `이미 저장한 기록은 남습니다.`를 보여 준다. 앱마다 `{이름} 빼기`라는 이름의 단추를 둔다.
  - `기록 모두 지우기`를 한 번 누르면 단추가 `정말 지우기`로 바뀌고 `고정하지 않은 기록을 모두 지웁니다. 되돌릴 수 없습니다.`를 보여 준다. 포커스가 다른 곳으로 가면 처음으로 돌아간다. 저장과 지우기 모두 `event.detail > 1`인 클릭은 무시한다.
  - 조합 중이 아닐 때의 `Esc`가 `closeSettings`를 부른다.
  - 아래 줄에 톱니바퀴 단추(`설정`, `Ctrl+,`)를 `작업` 옆에 둔다.
  - `useTauriEvents`는 시작할 때 `get_compact`로 접은 상태를 맞추고, `settings:shown`에 `openSettings`를 부른다.
- [ ] **Step 4: 통과 확인.** `npm test`와 `npm run build` → 통과
- [ ] **Step 5: 눈으로 확인.** M5와 같은 방법으로 가짜 데이터를 넣은 브라우저에서 밝은/어두운 테마와 680px/380px 네 가지를 찍는다. 제외 앱 10개, 긴 앱 이름, 확인 문구, 오류 문구도 본다. 확인용 코드는 커밋하지 않는다.
- [ ] **Step 6: 커밋.** `feat: add the settings screen`

### Task 5: M5에서 미룬 작은 문제

**Files:**
- Modify: `src/store/useClipboardStore.ts`(+test), `src/hooks/useKeyboardNav.ts`(+test), `src/components/HistoryItemCard.tsx`

**Interfaces:**
- Produces: `paste(mode: PasteMode, id?: number)`: 둘째 인자가 순서에서 항목 번호로 바뀐다. `Alt+숫자`는 `pasteNumber(index: number)`가 맡는다.

- [ ] **Step 1: 실패하는 테스트.** `useClipboardStore.test.ts`
  - `a number means the row that was visible`: 항목 1, 2, 3이 보일 때 `load()`를 시작하고 `pasteNumber(1)`을 부른 뒤 `[9, 1, 2, 3]`이 도착하면 2를 붙여넣는다.
  - `a number typed after a new search means its results`: `setQuery` 직후의 `pasteNumber(0)`은 새 결과의 첫 항목을 붙여넣는다. 기존 `a paste follows the newest of several searches`도 `pasteNumber`로 바꿔 통과한다.
  - `a fresh pin is asked about before deleting`: `togglePin()`에 `true`가 돌아온 직후, 목록이 다시 오기 전에 `remove()`를 부르면 `delete_item` 대신 `고정한 항목입니다. 한 번 더 누르면 삭제합니다.`가 보인다.
  - `pressing reveal twice ends hidden`: 첫 응답 전에 `toggleReveal()`을 두 번 부르면 마지막 요청은 `{ reveal: false }`이고, 늦게 온 원문은 표시하지 않는다.
- [ ] **Step 2: 실패 확인.** `npm test` → 새 테스트가 실패한다.
- [ ] **Step 3: 구현.**
  - `pasteNumber`: 선택이 있으면(지금 검색의 목록이 보이면) 누른 순간의 `items[index].id`를 쓰고, 없으면 검색을 기다린 뒤 고른다. 두 번 클릭은 자기 `item.id`를 넘긴다.
  - `togglePin`은 돌아온 값으로 `items`의 `is_pinned`를 바로 바꾼다.
  - `toggleReveal`은 화면에 보이는 상태가 아니라 마지막으로 요청한 상태를 뒤집는다. 선택이 바뀌거나 `reset`하면 `false`로 돌아간다.
- [ ] **Step 4: 통과 확인.** `npm test`와 `npm run build` → 통과
- [ ] **Step 5: 커밋.** `fix: act on the item the user saw`

### Task 6: 아이콘과 설치 파일

**Files:**
- Create: `src-tauri/icons/icon.svg`, `src-tauri/installer.nsh`
- Modify: `src-tauri/icons/*`, `src-tauri/tauri.conf.json`

- [ ] **Step 1: 아이콘.** 1024×1024 SVG 하나를 그리고 `npm run tauri icon src-tauri/icons/icon.svg`로 만든다. 함께 생기는 `android`와 `ios` 폴더는 지운다. 32×32와 128×128을 밝은 배경과 어두운 배경에 놓고 알아볼 수 있는지 본다.
- [ ] **Step 2: 설치 설정.** `bundle.targets`는 `["nsis"]`, `bundle.windows.nsis`는 `installMode: "currentUser"`, `languages: ["Korean"]`, `installerHooks: "installer.nsh"`다.

```nsh
; The uninstaller itself only knows the WebView2 folder. The history lives in another one.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\ClipRefine"
  ${EndIf}
!macroend
```

- [ ] **Step 3: 빌드.** `npm run tauri build`를 백그라운드로 실행한다. Expected: 종료 코드 0, 출력에 `warning`과 `error` 없음, `src-tauri/target/release/bundle/nsis/ClipRefine_0.1.0_x64-setup.exe`가 생긴다. 만들어진 `installer.nsi`가 위 매크로 파일을 포함하는지 확인한다. 설치 파일은 실행하지 않는다.
- [ ] **Step 4: 커밋.** `feat: build an installer with its own icon`

### Task 7: 전체 확인과 실제 앱

- [ ] **Step 1: 전체 확인.** `npm test`, `npm run build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` → 모두 종료 코드 0. 최종 검토에서 코드가 바뀌면 설치 파일을 다시 빌드한다.
- [ ] **Step 2: 실제 앱 확인.** 설치 파일의 위치를 알려 주고 **사용자가 직접** 설치해서 확인한다. 안내에는 항목마다 누를 키와 정상일 때의 모습을 적는다.
  1. **설치:** 설치 파일을 실행하면 새 아이콘으로 트레이에 뜨고 이전 기록이 그대로 보인다.
  2. **단축키:** 트레이 → `설정`에서 `Ctrl+Shift+C`로 바꾸면 새 단축키로 열리고 `Alt+V`로는 열리지 않는다. 다시 `Alt+V`로 돌린다.
  3. **테마:** `어둡게`, `밝게`, `Windows 설정 따르기`가 저장하는 즉시 바뀐다.
  4. **제외 앱:** `notepad.exe`를 추가하고 저장한 뒤 메모장에서 복사하면 목록에 나타나지 않는다. 확인 후 목록에서 뺀다.
  5. **다른 창 누르기:** 설정을 연 채 다른 창을 눌러도 닫히지 않는다. 목록 화면에서는 전처럼 닫힌다.
  6. **보관 줄이기:** 보관 개수를 줄이고 저장을 누르면 지워질 개수를 묻는다. 거기서 `Esc`를 누르면 아무것도 지워지지 않는다. 지금 기록이 선택한 개수보다 적으면 묻지 않는 것이 정상이다.
  7. **다시 시작:** 자동 실행을 켜고 미리보기를 접은 뒤 Windows를 다시 시작하면, 창 없이 트레이에만 뜨고 바꾼 설정과 접은 상태가 그대로다.
  8. **제거:** 원할 때만 한다. `애플리케이션 데이터 삭제하기`를 **끄고** 제거한 뒤 다시 설치하면 기록이 남아 있다.

## M6에서 하지 않는 것

- 자동 업데이트(네트워크를 쓴다), 코드 서명(인증서가 필요하다), `.msi`
- `애플리케이션 데이터 삭제하기`를 켠 제거의 실제 실행. 사용자의 기록이 지워지므로 스크립트 내용과 컴파일만 확인한다.
- 제외 앱을 추가할 때 이미 저장된 기록을 지우는 일
- 삭제 되돌리기, 검색어 강조 표시, `ts_local`의 밀리초, 따옴표 없는 여러 단어 비밀번호의 나머지 단어 가리기
