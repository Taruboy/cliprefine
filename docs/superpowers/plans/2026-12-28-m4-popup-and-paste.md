# M4: 팝업, 트레이, 자동 붙여넣기 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `Alt+V`로 팝업을 열고, 고른 항목을 원래 쓰던 앱에 바로 붙여넣는다. 앱은 트레이에 남아 계속 수집한다.

**Architecture:** `core/paster.rs`가 항목과 붙여넣기 방식을 클립보드에 쓸 내용으로 바꾸고, 대상 창에 `Ctrl+V`를 보낸다. `window.rs`는 팝업의 위치와 표시, 직전 창을 맡고, `tray.rs`는 트레이 메뉴를 맡는다. `commands/paste.rs`가 이 셋을 순서대로 부른다. ClipRefine이 쓴 내용에는 전용 표시를 함께 넣어 감시기가 건너뛴다.

**Tech Stack:** M3와 같음. 추가: `tauri-plugin-global-shortcut` 2, `tauri-plugin-single-instance` 2, `tauri`의 `tray-icon` 기능, `windows`의 `Win32_UI_Input_KeyboardAndMouse` 기능

**Spec:** [설계 보완 문서](../specs/2026-12-28-cliprefine-design.md)(우선), [개발 명세서](../../cliprefine-spec.md) 5.4, 6, 7.1, 8장 M4

## 이 계획에서 정한 것

| 항목 | 결정 | 이유 |
|---|---|---|
| 자기 복사 무시 | 해시와 시각을 기억하는 대신, 클립보드에 `ClipRefine Item`이라는 전용 형식을 함께 쓴다. 감시기는 이 형식이 있으면 저장하지 않는다. | 알림이 늦거나 그사이 다른 복사가 끼어들어도 틀리지 않는다. 다른 앱이 새로 복사하면 표시가 사라지므로 정상으로 저장된다. |
| 포커스 순서 | 팝업을 숨기기 **전에** 직전 창으로 포커스를 넘긴다. | Windows는 지금 맨 앞에 있는 프로그램에만 전환을 확실히 허락한다. 실패하면 팝업이 남아 있어 알려 줄 수 있다. |
| 대상 확인 | 키를 보내기 직전에 맨 앞 창이 기억한 창인지 다시 확인하고, 아니면 보내지 않는다. | 비밀번호가 엉뚱한 창에 들어가는 것을 막는다. |
| `Enter`를 길게 누를 때 | `Enter`를 뗄 때까지 최대 1초 기다린 뒤 포커스를 넘긴다. 1초가 지나면 복사만 한다. | 누르고 있는 `Enter`가 대상 앱으로 넘어가면 메신저에서 메시지가 전송될 수 있다. |
| 수식 키 해제 | 왼쪽과 오른쪽 `Shift`, `Ctrl`, `Alt`, `Win`을 따로 확인해 눌린 것만 뗀다. | `VK_SHIFT`만 떼면 오른쪽 `Shift`는 눌린 채로 남는다. |
| 붙여넣을 곳이 없을 때 | 트레이나 앱 실행으로 연 팝업은 복사만 하고, 팝업에 `Ctrl+V` 안내를 보여준다. | 이때 직전 창은 작업 표시줄이나 탐색기라서 대상을 알 수 없다. |
| `SmartDefault` | 정제할 내용이 없으면 원본 글자를 **서식 없이** 붙여넣는다. | 서식과 함께 복사한 깨끗한 URL이나 JSON에서 HTML이 따라 붙지 않게 한다. |
| 줄바꿈 | 정제 결과의 `\n`은 `\r\n`으로 바꿔 쓴다. 원본과 `PlainText`는 그대로 쓴다. | 오래된 Windows 입력칸은 `\n`만으로 줄을 바꾸지 않는다. |
| 이미지 | 모든 방식에서 이미지를 쓴다(`Action`은 오류). `PNG`와 `CF_DIB`를 함께 넣고, `CF_DIB`의 투명한 곳은 흰색으로 채운다. | 투명도를 모르는 앱에서 검은 배경이 나오지 않게 한다. |
| 앱 시작 | 직접 실행하면 팝업을 한 번 보여준다. | 창이 없는 앱이라 아무 일도 없는 것처럼 보인다. 자동 실행 때는 M6에서 조용히 시작하게 한다. |
| 두 번째 실행 | 첫 번째 앱의 팝업을 열고 끝난다. | 기록을 두 앱이 동시에 다루지 않게 한다. |
| 단축키를 쓸 수 없을 때 | 알림을 보여주고 계속 실행한다. 트레이로 열 수 있다. | 단축키 변경은 M6에 생긴다. |
| 창 배경 투명 | M5로 미룬다. | 둥근 모서리와 테마를 만들 때 필요하다. |

## Global Constraints

- 자동 테스트는 사용자의 실제 클립보드를 쓰지 않는다. 클립보드 쓰기, 포커스, 키 입력을 부르는 테스트는 `tests/capture.rs`의 격리된 윈도 스테이션 안에서만 한다.
- 클립보드 내용을 로그, 오류 메시지, `Debug` 출력에 넣지 않는다.
- 원본(`raw_text`, `html_text`)은 바꾸지 않는다.
- 폴링으로 클립보드를 감지하지 않는다. 어떤 데이터도 외부로 보내지 않는다.
- 테스트 밖에서 `unwrap()` 금지. Win32 핸들과 메모리는 Drop으로 정리한다.
- 모든 명령은 `Result<T, String>`을 돌려준다.
- `paste_delay_ms`는 40으로 고정한다. 설정 화면은 M6이다.
- Cargo 명령은 `src-tauri`에서 실행한다. 실행 중인 ClipRefine은 먼저 닫는다. git 상태 조회에는 `GIT_OPTIONAL_LOCKS=0`을 쓴다.

## Review Focus

1. 붙여넣기 직전에 대상 창이 닫히거나 다른 창이 앞으로 나왔을 때: 키를 보내지 않고 복사 상태만 남긴다. (Task 4)
2. `Enter`를 길게 누르거나 두 번 눌렀을 때: 한 번만 붙여넣고, 대상 앱에 `Enter`가 넘어가지 않는다. (Task 4, 5)
3. 비밀번호를 붙여넣었을 때: Windows 클립보드 기록과 클라우드에 남지 않게 표시한다. (Task 2)
4. 다른 프로그램이 클립보드를 잡고 있을 때: 기존 클립보드 내용을 지우지 않고, 팝업에 오류를 보여준다. (Task 1, 5)
5. 낮은 해상도나 배율이 다른 모니터: 팝업이 화면 밖으로 나가지 않는다. (Task 3)

## 파일 구조

| 파일 | 역할 |
|---|---|
| `src-tauri/src/core/clipboard.rs` | 클립보드 쓰기와 전용 표시 추가 |
| `src-tauri/src/core/watcher.rs` | 전용 표시가 있으면 건너뛰기 |
| `src-tauri/src/core/storage.rs` | `mark_used` 추가 |
| `src-tauri/src/core/paster.rs` | 붙여넣을 내용 만들기, 키 보내기 |
| `src-tauri/src/window.rs` | 팝업 위치, 열기, 닫기, 직전 창 |
| `src-tauri/src/tray.rs` | 트레이 아이콘과 메뉴 |
| `src-tauri/src/commands/paste.rs` | `execute_paste`, `hide_popup` |
| `src/App.tsx` | 확인용 화면. M5에서 새 화면으로 바꾼다. |

---

### Task 1: 클립보드에 쓰고, 쓴 내용은 다시 저장하지 않기

**Files:**
- Modify: `src-tauri/src/core/clipboard.rs`, `src-tauri/src/core/watcher.rs`, `src-tauri/src/core/storage.rs`
- Test: `src-tauri/tests/capture.rs`, `storage.rs`의 `tests`

**Interfaces:**
- Produces:
  - `pub const OWN_ITEM: &str = "ClipRefine Item"`(`clipboard.rs`)
  - `Clipboard::replace(&self, formats: &[(u32, Vec<u8>)]) -> windows::core::Result<()>`
  - `Storage::mark_used(&self, id: i64, now: i64) -> Result<bool>`: `last_used_at`과 `use_count`를 갱신한다. 항목이 없으면 `false`

- [ ] **Step 1: 실패하는 테스트 작성.** `storage.rs`:

```rust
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
```

`tests/capture.rs`의 `watches_an_isolated_clipboard`에서 `drop(watcher)` 앞에 넣는다. `window`는 이 테스트 스레드에서 만든 메시지 전용 창이고, `replace`를 부르기 전에 `station_name()`이 `WinSta0`이 아닌지 확인한다.

```rust
// What ClipRefine writes itself is not a new copy.
let own = named_format(OWN_ITEM);
let board = Clipboard::open(window, Duration::from_secs(1)).unwrap();
board.replace(&[(own, vec![1]), text("직접 씀")]).unwrap();
assert_eq!(board.read(own, 16).unwrap()[0], 1);
drop(board);
ignored();
// The same text copied by a program is.
clipboard.put(&[text("직접 씀")]);
saved();
```

- [ ] **Step 2: 실패 확인.** `cargo test` → 컴파일 실패(`mark_used`, `replace`, `OWN_ITEM` 없음)
- [ ] **Step 3: 구현.**
  - `replace`는 모든 메모리를 **먼저** 할당하고 채운 다음 `EmptyClipboard`를 부른다. 할당에 실패하면 기존 클립보드가 그대로 남는다. `SetClipboardData`가 성공한 메모리는 Windows 소유이고, 나머지는 Drop에서 `GlobalFree`로 정리한다.
  - `watcher.rs`의 `read`는 클립보드를 연 직후, 다른 검사보다 먼저 `OWN_ITEM`이 있으면 `None`을 돌려준다.
- [ ] **Step 4: 통과 확인.** `cargo test` → 단위 87 passed, 통합 1 passed
- [ ] **Step 5: 커밋.** `feat: write to the clipboard without capturing it again`

### Task 2: 붙여넣을 내용 만들기

**Files:**
- Create: `src-tauri/src/core/paster.rs`
- Modify: `src-tauri/src/core/mod.rs`, `src-tauri/src/core/images.rs`, `src-tauri/src/dto.rs`

**Interfaces:**
- Consumes: Task 1의 `OWN_ITEM`, M3의 `refiner::{Source, refine, refine_default}`
- Produces:
  - `dto.rs`: `#[serde(tag = "type")] enum PasteMode { Raw, SmartDefault, PlainText, CopyOnly, Action { action_id: String } }`, `#[serde(rename_all = "snake_case")] enum PasteOutcome { Pasted, Copied }`
  - `images::to_dib(image: &RgbaImage) -> Result<Vec<u8>>`: 24비트 `CF_DIB`. 투명한 곳은 흰색과 섞는다.
  - `paster::formats(state: &AppState, id: i64, mode: &PasteMode) -> Result<Vec<(u32, Vec<u8>)>, String>`: 앞에서부터 `OWN_ITEM`, 비공개 표시, 내용 순서

- [ ] **Step 1: 실패하는 테스트 작성.** `text_of`는 `CF_UNICODETEXT`(13)를 문자열로 읽고, `action(id)`는 `PasteMode::Action`을 만드는 테스트 도우미다.

```rust
#[test]
fn each_mode_writes_the_right_form() {
    // (원문, HTML 있음, 방식, 기대 글자, HTML도 쓰는지)
    let url = "https://a.com/?utm_source=x&id=1";
    for (text, has_html, mode, expected, with_html) in [
        ("굵게", true, PasteMode::Raw, "굵게", true),
        ("굵게", true, PasteMode::CopyOnly, "굵게", true),
        ("굵게", true, PasteMode::PlainText, "굵게", false),
        ("굵게", true, PasteMode::SmartDefault, "굵게", false),
        (url, false, PasteMode::Raw, url, false),
        (url, false, PasteMode::SmartDefault, "https://a.com/?id=1", false),
        // Nothing to clean, but the formatting must still stay out.
        ("https://a.com/?id=1", true, PasteMode::SmartDefault, "https://a.com/?id=1", false),
        ("hello", false, action("text_upper"), "HELLO", false),
    ] { /* 저장한 뒤 text_of와 HTML Format 유무를 비교 */ }
}
```

  - `an_action_that_does_nothing_is_an_error`: `hello`에 `url_clean` → `Err("이 항목에는 쓸 수 없는 정제입니다.")`, 없는 id → `Err("항목을 찾을 수 없습니다.")`
  - `refined_lines_end_the_windows_way`: `{"a":1}`의 `SmartDefault` → `"{\r\n  \"a\": 1\r\n}"`. 원문 `"가\n나\r\n다"`의 `Raw`와 `PlainText` → 원문 그대로
  - `secrets_stay_out_of_windows_clipboard_history`: `password=hunter2`의 모든 방식에서 `CanIncludeInClipboardHistory`와 `CanUploadToCloudClipboard`가 4바이트 0이고 글자보다 앞에 있다. 일반 글에는 두 형식이 없다. 두 경우 모두 맨 앞은 `OWN_ITEM`
  - `images_are_written_for_old_and_new_programs`: 불투명 빨강과 완전 투명 픽셀로 된 2×1 이미지 → `PNG`는 저장한 이미지와 같고, `decode_dib(CF_DIB)`는 빨강과 흰색
  - `modes_arrive_under_their_ipc_names`: `{"type":"Raw"}`와 `{"type":"Action","action_id":"x"}`를 읽을 수 있고, `PasteOutcome::Copied`는 `"copied"`로 나간다.
- [ ] **Step 2: 실패 확인.** `cargo test --lib` → 컴파일 실패
- [ ] **Step 3: 구현.**
  - 저장소 잠금은 항목을 읽는 동안만 잡는다.
  - HTML은 저장된 `HTML Format` 내용에 NUL을 붙여 그대로 쓴다.
  - `to_dib`는 `image`의 BMP 인코더 결과에서 파일 머리 14바이트를 뺀 것이다.
  - 이미지 파일을 읽지 못하면 `Err("이미지를 읽을 수 없습니다.")`
- [ ] **Step 4: 통과 확인.** `cargo test --lib` → 93 passed
- [ ] **Step 5: 커밋.** `feat: prepare items for pasting`

### Task 3: 팝업, 단축키, 트레이, 하나만 실행

**Files:**
- Create: `src-tauri/src/window.rs`, `src-tauri/src/tray.rs`
- Modify: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces(`window.rs`):
  - `struct Popup { target: Mutex<Option<isize>> }`: `manage`로 등록한다. `HWND`는 스레드를 넘을 수 없어 정수로 둔다.
  - `fn position(area: &PhysicalRect<i32, u32>, scale: f64) -> PhysicalPosition<i32>`
  - `fn toggle(app: &AppHandle)`: 단축키용. 보이면 `dismiss`, 아니면 지금 맨 앞 창을 기억하고 연다.
  - `fn open(app: &AppHandle, target: Option<isize>)`: 위치를 정하고 보여준 뒤 포커스를 주고 `popup:shown`을 보낸다.
  - `fn dismiss(app: &AppHandle)`: 직전 창에 포커스를 돌려주고 숨긴다.
  - `fn on_event(window: &Window, event: &WindowEvent)`

- [ ] **Step 1: 실패하는 테스트 작성.** `the_popup_fits_on_every_screen`. 팝업은 680×460이다.

| 작업 영역(x, y, 너비, 높이) | 배율 | 기대 위치 |
|---|---|---|
| 0, 0, 1920, 1032 | 1.0 | 620, 237 |
| -2560, 0, 2560, 1400 | 1.5 | -1790, 322 |
| 0, 0, 1366, 728 | 1.25 | 258, 153 |
| 0, 40, 800, 400 | 1.0 | 60, 40 |

- [ ] **Step 2: 실패 확인.** `cargo test --lib` → 컴파일 실패
- [ ] **Step 3: 구현.**
  - 위치: 가로 가운데, 세로는 작업 영역의 23% 지점(정수로 `높이 * 23 / 100`). 아래가 잘리면 위로 올리고, 그래도 넘치면 작업 영역 맨 위에 맞춘다.
  - 모니터: 직전 창의 가운데가 있는 모니터. 직전 창이 없으면 마우스가 있는 모니터, 그것도 없으면 주 모니터.
  - 창 설정: 680×460, `visible: false`, `decorations: false`, `alwaysOnTop: true`, `skipTaskbar: true`, `resizable: false`
  - `on_event`: `Focused(false)`면 숨긴다(포커스는 건드리지 않는다). `CloseRequested`면 닫지 않고 숨긴다.
  - 플러그인: `single-instance`를 **맨 먼저** 등록한다. 기록을 열기 전에 두 번째 앱이 끝나야 한다. 콜백은 `open(app, None)`
  - 단축키: `Alt+V`의 `Pressed`에서만 `toggle`. 등록에 실패하면 별도 스레드에서 `다른 프로그램이 Alt+V를 쓰고 있어 단축키를 켤 수 없습니다. 작업 표시줄의 ClipRefine 아이콘을 눌러 열 수 있습니다.`를 알린다.
  - 트레이: 왼쪽 클릭은 `open(app, None)`. 메뉴는 `열기`, `수집 일시정지`(체크), `종료`. 일시정지는 `state.paused`를 바꾸고, 아이콘 설명을 `ClipRefine` 또는 `ClipRefine (일시정지)`로 바꾼다.
  - 시작이 끝나면 `open(app, None)`
- [ ] **Step 4: 통과 확인.** `cargo test --lib` → 94 passed. `cargo clippy --all-targets -- -D warnings` → 종료 코드 0
- [ ] **Step 5: 커밋.** `feat: open a popup with Alt+V and stay in the tray`

### Task 4: 직전 창에 붙여넣기

**Files:**
- Create: `src-tauri/src/commands/paste.rs`
- Modify: `src-tauri/src/core/paster.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src-tauri/tests/capture.rs`

**Interfaces:**
- Consumes: `paster::formats`, `Clipboard::replace`, `Storage::mark_used`, `window::{Popup, dismiss}`
- Produces:
  - `paster::paste_keys(is_down: impl Fn(VIRTUAL_KEY) -> bool) -> Vec<(VIRTUAL_KEY, bool)>`: 두 번째 값은 키를 떼는지 여부
  - `paster::wait_until(limit: Duration, done: impl Fn() -> bool) -> bool`: 5ms 간격으로 확인한다.
  - `paster::focus(target: HWND) -> bool`: `Enter`가 떼어질 때까지 최대 1초, 그다음 포커스가 옮겨질 때까지 최대 300ms 기다린다.
  - `paster::paste_into(target: HWND) -> bool`: 맨 앞 창이 `target`일 때만 키를 보낸다.
  - 명령 `execute_paste(id: i64, mode: PasteMode) -> Result<PasteOutcome, String>`, `hide_popup() -> Result<(), String>`

- [ ] **Step 1: 실패하는 테스트 작성.** `paster.rs`:

```rust
#[test]
fn held_modifiers_are_released_before_pasting() {
    let paste = [(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)];
    assert_eq!(paste_keys(|_| false), paste);
    let keys = paste_keys(|key| key == VK_RSHIFT || key == VK_LMENU);
    assert_eq!(keys[..2], [(VK_RSHIFT, true), (VK_LMENU, true)]);
    assert_eq!(keys[2..], paste);
}

#[test]
fn waiting_ends_when_done_or_out_of_time() {
    assert!(wait_until(Duration::ZERO, || true));
    let start = Instant::now();
    assert!(!wait_until(Duration::from_millis(30), || false));
    assert!(start.elapsed() >= Duration::from_millis(30));
}
```

`tests/capture.rs`의 격리된 화면에는 맨 앞 창이 없으므로, `paste_into(window)`와 `focus(window)`는 `false`여야 한다.

- [ ] **Step 2: 실패 확인.** `cargo test` → 컴파일 실패
- [ ] **Step 3: 구현.** `execute_paste`는 `#[tauri::command(async)]`이고 순서는 다음과 같다.
  1. 다른 붙여넣기가 진행 중이면(`Mutex::try_lock` 실패) `Err("이미 붙여넣는 중입니다.")`
  2. `formats`를 만들고, 팝업 창을 소유자로 클립보드를 연다(100ms까지 재시도). 열지 못하면 `Err("다른 프로그램이 클립보드를 쓰고 있습니다. 다시 시도해 주세요.")`
  3. `replace`한 뒤 클립보드를 닫고, `mark_used`와 `clipboard:updated`. `mark_used`가 실패해도 붙여넣기는 계속한다.
  4. `CopyOnly`거나 직전 창이 없으면 팝업을 둔 채 `Copied`
  5. `focus(target)`가 `false`면 팝업을 둔 채 `Copied`
  6. 팝업을 숨기고 40ms 기다린 뒤 `paste_into(target)`. 결과에 따라 `Pasted` 또는 `Copied`

  키는 `SendInput` 한 번으로 모두 보낸다. 오른쪽 `Ctrl`, 오른쪽 `Alt`, `Win`에는 `KEYEVENTF_EXTENDEDKEY`를 붙인다. 관리자 권한 창이 입력을 막아도 오류로 다루지 않는다.
- [ ] **Step 4: 통과 확인.** `cargo test` → 단위 96 passed, 통합 1 passed
- [ ] **Step 5: 커밋.** `feat: paste the chosen item into the previous window`

### Task 5: 확인용 화면과 실제 확인

**Files:**
- Modify: `src/App.tsx`, `src/types/ipc.ts`, `src/index.css`

**Interfaces:**
- Consumes: `execute_paste`, `hide_popup`, 이벤트 `popup:shown`
- Produces: `ipc.ts`의 `PasteMode`, `PasteOutcome`

- [ ] **Step 1: 확인용 화면.**
  - `popup:shown`을 받으면 목록을 다시 읽고 첫 항목을 고른다. 고른 항목 아래에 M3의 미리보기를 보여준다.
  - 키: `↑`/`↓` 이동, `Enter` 원본, `Shift+Enter` 정제, `Ctrl+Enter` 텍스트만, `Ctrl+C` 복사만(글자를 선택했으면 그 글자를 복사), `Esc` 닫기. `event.repeat`인 `Enter`는 무시한다.
  - 마우스: 항목을 누르면 고르고, 미리보기 위의 단추(`원본`, `정제`, `텍스트만`, `복사만`)와 정제 액션 단추로 실행한다.
  - 결과가 `copied`면 `복사했습니다. 붙여넣을 곳에서 Ctrl+V를 누르세요.`를 `role="status"`로 보여준다. 오류는 지금처럼 `role="alert"`로 보여준다.
  - `body`에 불투명한 배경색을 준다.
- [ ] **Step 2: 전체 확인.** `npm run build`와 `cargo test`를 동시에 실행한 뒤 `cargo clippy --all-targets -- -D warnings`와 `cargo fmt --check`를 실행한다. Expected: 단위 96개와 통합 1개 통과, 나머지는 종료 코드 0
- [ ] **Step 3: 커밋.** `feat: choose and paste items from the popup`
- [ ] **Step 4: 실제 앱 확인.** 화면이 내장된 디버그 빌드를 사용자 터미널에서 실행하고, **사용자가 직접** 확인한다.
  1. 메모장과 브라우저 입력칸에서 `Alt+V` → `Enter`: 팝업이 닫히고 1초 안에 붙는다. 다시 열면 같은 항목이 맨 위에 하나만 있다.
  2. `Shift+Enter`로 추적 정보가 붙은 URL을, `Ctrl+Enter`로 서식 있는 글을 붙여넣는다.
  3. `Enter`를 길게 눌러도 메모장에 빈 줄이 생기지 않는다.
  4. 이미지를 그림판에 붙여넣는다.
  5. `Esc`와 `Alt+V`로 닫으면 원래 앱에서 바로 입력할 수 있다. 다른 창을 누르면 팝업이 닫힌다.
  6. 트레이로 열어 항목을 고르면 복사 안내가 나온다. 일시정지 중에는 저장되지 않는다. 앱을 한 번 더 실행하면 기존 팝업이 열린다.
  7. Windows 클립보드 기록(`Win+V`)을 켜 두었다면, `password=` 항목을 붙여넣어도 그 기록에 남지 않는다.

## M4에서 하지 않는 것

완성된 두 칸 화면, 검색창, `Ctrl+R` 보기, `Alt+1~9`, `toggle_pause` 명령과 `watcher:pause-changed` 이벤트(M5). 단축키, 지연 시간, 자동 실행 설정(M6). 관리자 권한으로 실행한 앱에는 자동으로 붙여넣지 못하고 복사만 된다. 여러 모니터의 실제 동작은 이 PC에 모니터가 하나라서 위치 계산 테스트로만 확인한다.
