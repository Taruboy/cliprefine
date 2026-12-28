# M2: 클립보드 수집 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 앱이 켜져 있는 동안 복사한 텍스트와 이미지를 유형별로 분류하고, 민감한 부분은 가려서 암호화 저장소에 쌓는다.

**Architecture:** `watcher.rs`가 전용 스레드에서 `WM_CLIPBOARDUPDATE`를 기다렸다가 클립보드를 `Snapshot`으로 읽는다. 읽기 전에 `security.rs`가 저장해도 되는지 판단한다. `capture.rs`는 Win32를 모르는 채로 `Snapshot`을 분류하고 가려서 저장한다. 화면에는 확인용 단순 목록만 둔다.

**Tech Stack:** M1과 같음. 추가: `regex` 1, `url` 2, `sha2` 0.11, `image` 0.25(`png`, `bmp`만)

**Spec:** [설계 보완 문서](../specs/2026-12-28-cliprefine-design.md)(우선), [개발 명세서](../../cliprefine-spec.md)

## 이 계획에서 정한 것

설계에 없거나 그대로 두면 문제가 되는 부분이다.

| 항목 | 결정 | 이유 |
|---|---|---|
| 웹페이지에서 복사한 비밀번호 | 비밀번호 모양 검사를 `plain_text`와 `rich_text`에 모두 적용 | 브라우저 복사는 HTML이 붙어 `rich_text`가 되므로, 설계대로면 가려지지 않는다. |
| 비밀번호 모양에서 제외 | 설계의 이메일, 경로, 파일 이름에 UUID, `PROJ-1234` 같은 티켓 번호, 버전 번호 추가 | 자주 복사하지만 비밀번호가 아니다. |
| 한글 이름표 | `비밀번호`, `비번`, `암호` 뒤의 값도 가림 | 한국어 메모가 흔하다. |
| 출처 앱 | 클립보드 소유 창의 프로그램. 없으면 활성 창 | 활성 창은 복사한 앱이 아닐 수 있다. |
| 제외 앱 | 소유 창과 활성 창 중 **하나라도** 목록에 있으면 저장 안 함 | 보안 쪽으로 넓게 막는다. |
| 제외 목록을 읽지 못할 때 | 저장 안 함 | 확인할 수 없으면 저장하지 않는다. |
| 서식 있는 재복사(M1에서 미룸) | HTML이 새로 들어오면 유형도 새 분류로 바꾸고, 서식 없는 재복사로는 되돌리지 않음 | 저장된 서식을 `Enter`에서 쓸 수 있어야 한다. |
| `html_text` | Windows가 준 `HTML Format` 원문 전체 | Word 등은 서식을 조각 바깥에 둔다. |
| PDF 줄바꿈 감지 | 줄 구조가 없고, 이어지는 줄의 길이 중앙값이 20자 이상일 때만 | `사과↵배↵포도` 같은 짧은 목록을 합치지 않는다. |
| 앱 이름 | exe 이름에서 `.exe`를 뺀 값 | 표시용 이름 조회는 아직 필요 없다. |

`has_refinement`는 정제 엔진이 생기는 M3 전까지 항상 `0`이다. M3에서 기존 항목을 한 번 다시 계산한다.

## Global Constraints

- 타이머 폴링 금지. 감지는 `AddClipboardFormatListener`로만 한다.
- 텍스트는 UTF-8 `1MB`(1,048,576바이트), 이미지는 PNG로 저장할 크기 `10MB`(10,485,760바이트)를 넘으면 건너뛴다. 6,400만 화소를 넘는 이미지는 압축을 풀지 않는다.
- 보관 기본값: 1,000개, 30일
- 클립보드 내용을 로그, 오류 메시지, `Debug` 출력에 넣지 않는다.
- 테스트 밖에서 `unwrap()` 금지. 열린 클립보드와 잠근 메모리는 Drop 가드로 닫는다.
- **자동 테스트는 사용자의 실제 클립보드를 절대 쓰지 않는다.** 클립보드를 쓰는 테스트는 격리된 윈도우 스테이션 안에서만 돌고, `WinSta0`이면 쓰기 전에 실패한다. 자식 프로세스는 격리를 벗어나므로 띄우지 않는다.
- Cargo 명령은 `src-tauri`에서 실행한다. git 상태 조회에는 `GIT_OPTIONAL_LOCKS=0`을 쓴다.

## Review Focus

1. `https://a.com 그리고 설명`처럼 URL 뒤에 글이 붙은 문장: URL로 분류하지 않는다. (Task 1)
2. 200자 미리보기의 경계에 걸친 비밀번호: 잘린 조각도 보이지 않는다. (Task 2)
3. 깨진 이미지 데이터나 거대한 크기를 주장하는 헤더: 앱이 멈추거나 죽지 않고 건너뛴다. (Task 3, 6)
4. 같은 이미지를 가리키는 항목이 지워진 뒤 다시 복사했을 때: 파일이 다시 생기고 열린다. (Task 5)
5. 다른 프로그램이 클립보드를 잠깐 잡고 있을 때: 다시 시도해서 저장한다. (Task 6)

## 파일 구조

| 파일 | 역할 |
|---|---|
| `src-tauri/src/core/classifier.rs` | 유형 판별, 메타데이터, 줄 구조 판별 |
| `src-tauri/src/core/sensitive.rs` | 민감한 부분 찾기, 가리기, 미리보기 만들기 |
| `src-tauri/src/core/images.rs` | 이미지 해석, 썸네일, 암호화 파일 저장과 삭제 |
| `src-tauri/src/core/capture.rs` | `Snapshot` 하나를 저장하는 전체 과정 |
| `src-tauri/src/core/security.rs` | 민감 포맷, 제외 앱, 일시정지 판단 |
| `src-tauri/src/core/watcher.rs` | Win32 감시 스레드와 클립보드 읽기 |
| `src-tauri/src/state.rs` | `AppState` |
| `src-tauri/src/commands/history.rs` | `query_history` |
| `src-tauri/tests/capture.rs` | 격리된 클립보드에서 도는 통합 테스트 |

---

### Task 1: 유형 분류

**Files:**
- Create: `src-tauri/src/core/classifier.rs`(테스트 포함)
- Modify: `src-tauri/src/core/mod.rs`, `src-tauri/Cargo.toml`(`regex`, `url`)

**Interfaces:**
- Produces:
  - `pub struct Classified { pub content_type: ContentType, pub metadata_json: String }`
  - `pub fn classify(text: &str, has_html: bool) -> Classified`
  - `pub fn has_line_structure(text: &str) -> bool`, `pub fn is_wrapped_prose(text: &str) -> bool`(M3에서도 사용)

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
fn kind(text: &str) -> ContentType { classify(text, false).content_type }

#[test]
fn classifies_by_priority() {
    use ContentType::*;
    for (text, expected) in [
        ("#fff", Color), (" #1E90FF ", Color), ("#1e90ff80", Color), ("#ffff", PlainText), ("#ggg", PlainText),
        ("rgb(255, 0, 10)", Color), ("rgb(256, 0, 0)", PlainText), ("rgba(0,0,0,0.5)", Color),
        ("hsl(210, 50%, 40%)", Color), ("hsl(210, 150%, 40%)", PlainText),
        ("1735344000", Timestamp), ("1735344000000", Timestamp), ("946684800", PlainText),
        ("0946684799", PlainText), ("4102444800", PlainText), ("173534400", PlainText),
        ("https://example.com/a?b=1", Url), ("HTTP://EXAMPLE.COM", Url), ("ftp://example.com", PlainText),
        ("https://a.com 그리고 설명", PlainText), ("https://a.com\nhttps://b.com", PlainText),
        (r#"{"a":1}"#, CodeJson), (" [1, 2] ", CodeJson), ("{a:1}", PlainText), ("그냥 문장입니다.", PlainText),
    ] {
        assert_eq!(kind(text), expected, "{text}");
    }
}

#[test]
fn html_makes_rich_text_but_specific_types_win() {
    assert_eq!(classify("굵은 글씨", true).content_type, ContentType::RichText);
    assert_eq!(classify("https://a.com", true).content_type, ContentType::Url);
    assert_eq!(classify(r#"{"a":1}"#, true).content_type, ContentType::CodeJson);
}

const PDF: &str = "클립보드 기록을 보관하는 도구는 많지만 붙여넣기 전에\r\n내용을 다듬어 주는 도구는 드물다. 그래서 이 문서는 복사한\r\n글을 정리하는 방법을 설명하고 실제로 적용하는 과정을\r\n차례대로 보여 준다.";

#[test]
fn detects_wrapped_prose_but_keeps_structured_lines() {
    assert_eq!(kind(PDF), ContentType::RichText);
    for text in [
        "fn main() {\n    println!(\"hello, wide world\");\n    println!(\"bye, wide world\");\n}",
        "- 첫 번째로 해야 하는 꽤 긴 할 일 항목\n- 두 번째로 해야 하는 꽤 긴 할 일 항목\n- 세 번째로 해야 하는 꽤 긴 할 일 항목",
        "1. 첫 번째로 해야 하는 꽤 긴 할 일 항목\n2. 두 번째로 해야 하는 꽤 긴 할 일 항목\n3. 세 번째 항목",
        "이름이 들어가는 칸\t두 번째로 값이 들어가는 칸\n이름이 들어가는 칸\t두 번째로 값이 들어가는 칸\n이름\t값",
        "사과\n배\n포도\n수박",
        "이 줄은 스스로 완결된 하나의 문장입니다.\n이 줄도 스스로 완결된 하나의 문장입니다.\n마지막 줄입니다.",
        "빈 줄로 나뉜 첫 번째 문단의 내용입니다\n\n빈 줄로 나뉜 두 번째 문단의 내용입니다\n\n마지막 문단",
    ] {
        assert_eq!(kind(text), ContentType::PlainText, "{text}");
    }
}

#[test]
fn metadata_describes_the_value() {
    let meta = |t| serde_json::from_str::<serde_json::Value>(&classify(t, false).metadata_json).unwrap();
    assert_eq!(meta("https://Example.com/a"), serde_json::json!({ "host": "example.com" }));
    assert_eq!(meta("1735344000"), serde_json::json!({ "epoch_ms": 1735344000000_i64 }));
    assert_eq!(meta("1735344000123"), serde_json::json!({ "epoch_ms": 1735344000123_i64 }));
    assert_eq!(meta("글"), serde_json::json!({}));
}
```

- [ ] **Step 2: 실패 확인.** `cargo test --lib classifier` → 함수가 없어 컴파일 실패
- [ ] **Step 3: 구현.**
  - 시각 범위는 초 기준 `946_684_800..4_102_444_800`. URL은 앞뒤 공백을 뺀 뒤 안에 공백이 있으면 제외하고 호스트가 있어야 한다.
  - `has_line_structure`: 비어 있지 않은 줄 중 하나라도 들여쓰기(탭 또는 공백 2칸 이상)로 시작하거나, 탭을 포함하거나, `{`, `}`, `;`로 끝나거나, `- `, `* `, `• `, `숫자. `, `숫자) `로 시작하면 참
  - `is_wrapped_prose`: `\r\n`을 `\n`으로 바꾸고 본다. 줄 구조가 없고, 바로 다음 줄이 비어 있지 않으면서 `. ! ? 。 …`(뒤에 닫는 따옴표나 괄호 허용)로 끝나지 않는 줄이 2개 이상이며, 그 줄들의 글자 수 중앙값이 20 이상이면 참
- [ ] **Step 4: 통과 확인.** `cargo test --lib classifier` → 4 passed
- [ ] **Step 5: 커밋.** `feat: classify copied text`

### Task 2: 민감 정보 찾기와 가리기

**Files:**
- Create: `src-tauri/src/core/sensitive.rs`(테스트 포함)
- Modify: `src-tauri/src/core/mod.rs`

**Interfaces:**
- Produces:
  - `pub fn find(text: &str, content_type: ContentType) -> Vec<Range<usize>>`(바이트 위치, 정렬되고 겹치지 않음)
  - `pub fn mask(text: &str, secrets: &[Range<usize>]) -> String`(각 구간을 `•` 8개로 교체)
  - `pub fn preview(text: &str, secrets: &[Range<usize>]) -> String`(가린 **뒤** 연속 공백과 줄바꿈을 한 칸으로 줄이고 앞 200자)

- [ ] **Step 1: 실패하는 테스트 작성.** 토큰 예시는 저장소 검사 도구가 진짜로 오인하지 않게 `repeat`으로 만든다.

```rust
fn masked(text: &str) -> String { mask(text, &find(text, ContentType::PlainText)) }

#[test]
fn masks_known_tokens_inside_text() {
    let a = |n| "aB3".repeat(20)[..n].to_string();
    for token in [
        format!("ghp_{}", a(36)), format!("github_pat_{}", a(30)), format!("AKIA{}", "A1".repeat(8)),
        format!("sk-{}", a(40)), format!("sk-ant-api03-{}", a(40)), format!("xoxb-{}", a(24)),
        format!("AIza{}", a(35)), format!("eyJ{0}.eyJ{0}.{0}", a(20)),
        format!("-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----", a(40)),
        format!("-----BEGIN PRIVATE KEY-----\n{}", a(40)),
    ] {
        assert_eq!(masked(&format!("앞 {token}")), "앞 ••••••••", "{token}");
    }
}

#[test]
fn masks_only_the_named_value() {
    for (text, expected) in [
        ("password=hunter2 next", "password=•••••••• next"),
        ("https://a.com/?token=abc&page=2", "https://a.com/?token=••••••••&page=2"),
        (r#"{"api_key": "abc 123", "n": 1}"#, r#"{"api_key": "••••••••", "n": 1}"#),
        ("DB_SECRET: 'x y'", "DB_SECRET: '••••••••'"),
        ("비밀번호: 1234", "비밀번호: ••••••••"), ("비번 = abcd", "비번 = ••••••••"),
        ("postgres://user:p4ss@host/db", "postgres://user:••••••••@host/db"),
    ] {
        assert_eq!(masked(text), expected);
    }
}

#[test]
fn masks_password_like_words_in_plain_and_rich_text_only() {
    for word in ["Tr0ub4dor&3", "correct-Horse7", "aB3aB3aB3", "  P@ssw0rd!  "] {
        assert_eq!(masked(word).trim(), "••••••••", "{word}");
        assert_eq!(find(word, ContentType::RichText).len(), 1);
        assert!(find(word, ContentType::Url).is_empty());
    }
}

#[test]
fn leaves_everyday_text_alone() {
    for text in [
        "그냥 평범한 문장입니다.", "토큰을 새로 발급받으세요", "Meeting at 3PM!", "Ab1!", "password", "2026-12-28",
        "Kim.Minsu99@example.com", r"C:\Users\Me\File1", "/usr/Local/bin2", "Report_2026.PDF", "src/Main2.rs",
        "550e8400-e29b-41d4-a716-446655440000", "PROJ-1234", "v1.2.3-beta", "https://example.com/?page=2",
    ] {
        assert_eq!(masked(text), text);
    }
}

#[test]
fn preview_never_cuts_a_secret_open() {
    let text = format!("{}  password=SUPERSECRETVALUE\n끝", "가".repeat(185));
    let shown = preview(&text, &find(&text, ContentType::PlainText));
    assert_eq!(shown.chars().count(), 200);
    assert!(!shown.contains("SUPER"));
    assert_eq!(preview("a \r\n\t b", &[]), "a b");
}
```

- [ ] **Step 2: 실패 확인.** `cargo test --lib sensitive` → 컴파일 실패
- [ ] **Step 3: 구현.**
  - 정규식은 `LazyLock`에 한 번만 만든다. 이름 뒤 값의 이름은 `password|passwd|pwd|secret|token|api[_-]?key`(대소문자 무시, 앞에 `DB_` 같은 접두어 허용)와 `비밀번호|비번|암호`, 구분 기호는 `:`와 `=`. 값은 따옴표가 있으면 따옴표 안쪽 전체, 없으면 공백·`&`·따옴표 전까지다.
  - 비밀번호 모양: 앞뒤 공백을 뺀 전체가 출력 가능한 ASCII 8~64자이고 대문자·소문자·숫자·기호 중 세 종류 이상. 이메일, `/`나 `\`가 들어간 경로, 확장자(`.` 뒤 영문자로 시작하는 1~5자)로 끝나는 이름, UUID, `^[A-Z]+-\d+$`, `^v?\d+(\.\d+)+`로 시작하는 버전은 제외
- [ ] **Step 4: 통과 확인.** `cargo test --lib sensitive` → 5 passed
- [ ] **Step 5: 커밋.** `feat: find and mask secrets`

### Task 3: 암호화 이미지 파일

**Files:**
- Create: `src-tauri/src/core/images.rs`(테스트 포함)
- Modify: `src-tauri/src/core/mod.rs`, `src-tauri/src/core/storage.rs`(오류 종류 추가), `src-tauri/Cargo.toml`(`image`, `sha2`)

**Interfaces:**
- Consumes: `crypto::{protect, unprotect}`
- Produces:
  - `StorageError::Image(image::ImageError)`
  - `pub fn decode_dib(data: &[u8]) -> Option<RgbaImage>`, `pub fn decode_png(data: &[u8]) -> Option<RgbaImage>`
  - `pub struct EncodedImage { pub hash: String, pub width: u32, pub height: u32, pub byte_size: i64, png: Vec<u8>, thumb: Vec<u8> }`, 메서드 `image_file(&self) -> String`(`{hash}.bin`), `thumb_file(&self) -> String`(`thumb_{hash}.bin`)
  - `pub fn encode(image: &RgbaImage, max_bytes: usize) -> Result<Option<EncodedImage>, StorageError>`(PNG가 `max_bytes`를 넘으면 `None`)
  - `pub struct ImageStore { dir: PathBuf }`
    - `new(data_dir: &Path) -> ImageStore`(폴더 `images`)
    - `write(&self, image: &EncodedImage) -> Result<(), StorageError>`
    - `load(&self, file: &str) -> Result<Vec<u8>, StorageError>`(PNG)
    - `remove(&self, files: &[String]) -> Result<(), StorageError>`
    - `sweep(&self, keep: &HashSet<String>) -> Result<(), StorageError>`

- [ ] **Step 1: 실패하는 테스트 작성.** 도우미 `red(w, h) -> RgbaImage`, `dib(w: i32, h: i32, bits: u16) -> Vec<u8>`(40바이트 헤더와 빨간 화소, 32비트는 알파 0)를 둔다.

```rust
#[test]
fn reads_screenshot_bitmaps_as_opaque() {
    for bits in [24, 32] {
        let image = decode_dib(&dib(4, 3, bits)).unwrap();
        assert_eq!((image.width(), image.height()), (4, 3));
        assert!(image.pixels().all(|p| p.0 == [255, 0, 0, 255]), "{bits}");
    }
}

#[test]
fn rejects_broken_or_enormous_images() {
    assert!(decode_dib(&[]).is_none());
    assert!(decode_dib(&dib(4, 3, 32)[..45]).is_none());
    let mut enormous = dib(1, 1, 32);
    enormous[4..8].copy_from_slice(&40_000_i32.to_le_bytes());
    enormous[8..12].copy_from_slice(&40_000_i32.to_le_bytes());
    assert!(decode_dib(&enormous).is_none());
    assert!(decode_png(b"not a png").is_none());
}

#[test]
fn same_pixels_share_a_hash_and_large_files_are_refused() {
    let a = encode(&red(300, 100), usize::MAX).unwrap().unwrap();
    assert_eq!(a.hash, encode(&red(300, 100), usize::MAX).unwrap().unwrap().hash);
    assert_ne!(a.hash, encode(&red(100, 300), usize::MAX).unwrap().unwrap().hash);
    assert!(encode(&red(300, 100), 10).unwrap().is_none());
}

#[test]
fn files_are_encrypted_and_thumbnails_are_small() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    for (width, thumb_width) in [(480, 240), (100, 100)] {
        let e = encode(&red(width, 50), usize::MAX).unwrap().unwrap();
        store.write(&e).unwrap();
        let raw = std::fs::read(dir.path().join("images").join(e.image_file())).unwrap();
        assert!(!raw.windows(4).any(|w| w == b"\x89PNG"));
        assert_eq!(decode_png(&store.load(&e.image_file()).unwrap()).unwrap(), red(width, 50));
        assert_eq!(decode_png(&store.load(&e.thumb_file()).unwrap()).unwrap().width(), thumb_width);
    }
}

#[test]
fn removes_listed_files_and_sweeps_unknown_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    let (a, b) = (encode(&red(1, 1), 999).unwrap().unwrap(), encode(&red(2, 1), 999).unwrap().unwrap());
    store.write(&a).unwrap();
    store.write(&b).unwrap();
    store.remove(&[a.image_file(), a.thumb_file(), "missing.bin".into()]).unwrap();
    assert!(store.load(&a.image_file()).is_err());
    store.sweep(&[b.image_file()].into()).unwrap();
    assert!(store.load(&b.image_file()).is_ok());
    assert!(store.load(&b.thumb_file()).is_err());
}
```

- [ ] **Step 2: 실패 확인.** `cargo test --lib images` → 컴파일 실패
- [ ] **Step 3: 구현.** DIB는 `BmpDecoder::new_without_file_header`로 읽고, 화소를 풀기 전에 크기를 확인한다. 해시는 너비, 높이(각각 리틀 엔디언 4바이트), RGBA 순으로 SHA-256을 계산한다. 파일은 임시 이름으로 쓴 뒤 이름을 바꾼다. `remove`는 없는 파일을 무시하고, `sweep`은 `images` 폴더의 `.bin`과 남은 임시 파일만 지운다.
- [ ] **Step 4: 통과 확인.** `cargo test --lib images` → 5 passed
- [ ] **Step 5: 커밋.** `feat: store clipboard images encrypted`

### Task 4: 저장소 보완

**Files:**
- Modify: `src-tauri/src/core/storage.rs`, `src-tauri/src/dto.rs`

**Interfaces:**
- Produces:
  - `Storage::set_excluded_apps(&mut self, exes: &[String], now: i64) -> Result<(), StorageError>`(목록 전체 교체), `Storage::excluded_apps(&self) -> Result<Vec<String>, StorageError>`(이름순), `Storage::is_excluded(&self, exe: &str) -> Result<bool, StorageError>`
  - `Storage::image_files(&self) -> Result<HashSet<String>, StorageError>`
  - `NewItem`, `StoredItem`, `ClipboardItemDto`에서 `Debug` 제거

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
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
    s.set_excluded_apps(&["notepad.exe".into(), " NOTEPAD.EXE ".into(), "".into(), "KeePass.exe".into()], 1).unwrap();
    assert_eq!(s.excluded_apps().unwrap(), ["KeePass.exe", "notepad.exe"]);
    assert!(s.is_excluded("Notepad.exe").unwrap());
    assert!(!s.is_excluded("code.exe").unwrap());
    s.set_excluded_apps(&["code.exe".into()], 2).unwrap();
    assert!(!s.is_excluded("notepad.exe").unwrap());
}

#[test]
fn lists_every_referenced_image_file() {
    let (_d, s) = open();
    let mut image = text("i", "");
    image.image_path = Some("i.bin".into());
    image.thumb_path = Some("thumb_i.bin".into());
    s.upsert(&image, 1).unwrap();
    s.upsert(&text("t", "글"), 2).unwrap();
    assert_eq!(s.image_files().unwrap(), ["i.bin".to_string(), "thumb_i.bin".into()].into());
}
```

- [ ] **Step 2: 실패 확인.** 앞의 두 테스트만 먼저 실행해 값이 다르다는 실패를 보고, 나머지는 메서드가 없어 컴파일되지 않는 것을 확인한다.
- [ ] **Step 3: 구현.** `upsert`의 충돌 처리에 `content_type = CASE WHEN excluded.html_text IS NULL THEN content_type ELSE excluded.content_type END`와 `preview_snippet`, `is_sensitive` 갱신을 추가한다. 제외 앱 교체는 한 트랜잭션에서 한다.
- [ ] **Step 4: 통과 확인.** `cargo test --lib storage` → 25 passed
- [ ] **Step 5: 커밋.** `feat: track excluded apps and refresh recopied items`

### Task 5: 스냅숏 저장 과정

**Files:**
- Create: `src-tauri/src/state.rs`, `src-tauri/src/core/capture.rs`(테스트 포함)
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/core/mod.rs`

**Interfaces:**
- Consumes: Task 1~4의 함수
- Produces:
  - `pub struct AppState { storage: Mutex<Storage>, pub images: ImageStore, pub paused: AtomicBool }`
  - `AppState::open(dir: &Path, now: i64) -> Result<(AppState, Option<PathBuf>), StorageError>`(보관 정리와 `sweep`까지 실행. 두 번째 값은 `locked_dir`)
  - `AppState::storage(&self) -> MutexGuard<'_, Storage>`(잠금이 오염돼도 계속 사용)
  - `pub fn now_ms() -> i64`
  - `#[derive(Default)] pub struct Snapshot { pub text: Option<String>, pub html: Option<String>, pub image: Option<RgbaImage>, pub source_exe: Option<String> }`
  - `pub fn save(state: &AppState, snapshot: Snapshot, now: i64) -> Result<Option<i64>, StorageError>`(저장할 것이 없거나 너무 크면 `None`)

- [ ] **Step 1: 실패하는 테스트 작성.** 도우미 `state() -> (TempDir, AppState)`, `copy(&AppState, text: &str, now: i64) -> i64`, `picture(w: u32) -> Snapshot`(높이 1)을 둔다.

```rust
#[test]
fn stores_the_original_and_shows_a_masked_preview() {
    let (_d, s) = state();
    let id = copy(&s, "password=hunter2", 1);
    let got = s.storage().get(id).unwrap().unwrap().item;
    assert_eq!(got.raw_text.as_deref(), Some("password=hunter2"));
    assert_eq!(got.preview_snippet, "password=••••••••");
    assert!(got.is_sensitive && !got.has_refinement);
    assert_eq!(got.byte_size, 16);
}

#[test]
fn text_wins_over_an_image_and_records_its_source() {
    let (_d, s) = state();
    let snapshot = Snapshot { text: Some("셀 값".into()), source_exe: Some("EXCEL.EXE".into()), ..picture(2) };
    let id = save(&s, snapshot, 1).unwrap().unwrap();
    let got = s.storage().get(id).unwrap().unwrap().item;
    assert_eq!(got.content_type, ContentType::PlainText);
    assert_eq!((got.source_app_name.as_deref(), got.source_app_exe.as_deref()), (Some("EXCEL"), Some("EXCEL.EXE")));
    assert!(got.image_path.is_none());
}

#[test]
fn blank_text_falls_back_to_the_image() {
    let (_d, s) = state();
    let id = save(&s, Snapshot { text: Some(" \r\n".into()), ..picture(2) }, 1).unwrap().unwrap();
    let got = s.storage().get(id).unwrap().unwrap().item;
    assert_eq!(got.content_type, ContentType::Image);
    let meta: serde_json::Value = serde_json::from_str(&got.metadata_json).unwrap();
    assert_eq!(meta, serde_json::json!({ "width": 2, "height": 1 }));
    assert_eq!(got.preview_snippet, "이미지 2×1");
}

#[test]
fn skips_empty_and_oversized_content() {
    let (_d, s) = state();
    assert_eq!(save(&s, Snapshot::default(), 1).unwrap(), None);
    let sized = |n| Snapshot { text: Some("a".repeat(n)), ..Default::default() };
    assert!(save(&s, sized(1_048_576), 1).unwrap().is_some());
    assert_eq!(save(&s, sized(1_048_577), 1).unwrap(), None);
}

#[test]
fn oversized_html_is_dropped_but_the_text_is_kept() {
    let (_d, s) = state();
    let snapshot = Snapshot { text: Some("본문".into()), html: Some("a".repeat(1_048_577)), ..Default::default() };
    let id = save(&s, snapshot, 1).unwrap().unwrap();
    assert!(s.storage().get(id).unwrap().unwrap().item.html_text.is_none());
}

#[test]
fn expired_images_lose_their_files_and_can_be_copied_again() {
    let (_d, s) = state();
    let day = 86_400_000;
    let id = save(&s, picture(3), 0).unwrap().unwrap();
    let file = s.storage().get(id).unwrap().unwrap().item.image_path.unwrap();
    copy(&s, "새 항목", 31 * day);
    assert!(s.storage().get(id).unwrap().is_none());
    assert!(s.images.load(&file).is_err());
    save(&s, picture(3), 31 * day + 1).unwrap().unwrap();
    assert!(s.images.load(&file).is_ok());
}

#[test]
fn opening_removes_files_no_item_uses() {
    let dir = tempfile::tempdir().unwrap();
    let (s, _) = AppState::open(dir.path(), 1).unwrap();
    save(&s, picture(3), 1).unwrap();
    std::fs::write(dir.path().join("images/orphan.bin"), b"x").unwrap();
    drop(s);
    AppState::open(dir.path(), 2).unwrap();
    assert_eq!(std::fs::read_dir(dir.path().join("images")).unwrap().count(), 2);
}
```

- [ ] **Step 2: 실패 확인.** `cargo test --lib capture` → 컴파일 실패
- [ ] **Step 3: 구현.** 텍스트 해시는 `text\0` 뒤에 원문, 이미지 해시는 `image\0` 뒤에 `EncodedImage::hash`를 붙여 SHA-256으로 계산한다. 이미지는 저장소 잠금 밖에서 변환하고, 파일 쓰기 → `upsert` → `gc` → 지운 항목의 파일 삭제는 잠금 하나 안에서 한다. 파일 삭제 실패는 저장을 실패로 만들지 않는다(다음 시작 때 `sweep`이 지운다).
- [ ] **Step 4: 통과 확인.** `cargo test --lib` → 49 passed
- [ ] **Step 5: 커밋.** `feat: turn clipboard snapshots into history items`

### Task 6: 클립보드 감시

**Files:**
- Create: `src-tauri/src/core/security.rs`, `src-tauri/src/core/watcher.rs`, `src-tauri/tests/capture.rs`
- Modify: `src-tauri/src/core/mod.rs`, `src-tauri/Cargo.toml`

**Interfaces:**
- Consumes: `AppState`, `Snapshot`, `capture::save`, `decode_dib`, `decode_png`
- Produces:
  - `pub fn security::allows_capture(state: &AppState, apps: &[Option<String>]) -> bool`(일시정지, 제외 앱)
  - `pub fn security::has_private_marker() -> bool`(열린 클립보드에서 호출)
  - `pub struct Watcher`, `pub fn Watcher::start(state: Arc<AppState>, on_saved: impl Fn(i64) + Send + 'static) -> windows::core::Result<Watcher>`(Drop에서 스레드를 끝내고 기다림)

- [ ] **Step 1: 의존성과 빌드 설정.** `windows`에 `Win32_System_DataExchange`, `Win32_System_Memory`, `Win32_System_Threading`을 추가하고, 테스트용으로 `Win32_System_StationsAndDesktops`, `Win32_Security`, `Win32_Graphics_Gdi`를 `dev-dependencies`에 둔다. `[profile.release]`의 `panic = "abort"`를 지운다. 이상한 클립보드 데이터로 항목 하나가 실패해도 앱 전체가 꺼지지 않게 하기 위해서다.
- [ ] **Step 2: 실패하는 통합 테스트 작성.** `tests/capture.rs`에 `Isolated`를 만든다. 이름 없는 윈도우 스테이션과 데스크톱을 만들어 프로세스에 연결하고, 별도 스레드의 메시지 전용 창이 클립보드 소유자가 된다. 쓰기 직전에 스테이션 이름이 `WinSta0`이면 panic한다. `put_and_hold`는 쓰고 닫은 직후 클립보드를 다시 열어 그 시간만큼 잡고 있는다.

```rust
#[test]
fn watches_an_isolated_clipboard() {
    let clipboard = Isolated::new();
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::open(dir.path(), now_ms()).unwrap().0);
    let (tx, rx) = mpsc::channel();
    let watcher = Watcher::start(state.clone(), move |id| tx.send(id).unwrap()).unwrap();
    let saved = || rx.recv_timeout(Duration::from_secs(3)).expect("not captured");
    let ignored = || { rx.recv_timeout(Duration::from_millis(400)).expect_err("captured"); };
    let item = |id| state.storage().get(id).unwrap().unwrap().item;
    let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();

    clipboard.put(&[text("https://example.com")]);
    let url = item(saved());
    assert!(url.content_type == ContentType::Url);
    assert_eq!(url.source_app_exe, Some(me.clone()));

    clipboard.put(&[text("굵게"), html("<b>굵게</b>")]);
    let rich = item(saved());
    assert!(rich.content_type == ContentType::RichText);
    assert!(rich.html_text.unwrap().contains("<b>굵게</b>"));

    clipboard.put(&[dib(4, 3)]);
    assert!(item(saved()).content_type == ContentType::Image);
    clipboard.put(&[broken_dib()]);
    ignored();

    for marker in ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"] {
        clipboard.put(&[text("비밀"), custom(marker, &[0])]);
        ignored();
    }
    clipboard.put(&[text("비밀"), custom("CanIncludeInClipboardHistory", &0u32.to_le_bytes())]);
    ignored();
    clipboard.put(&[text("허용"), custom("CanIncludeInClipboardHistory", &1u32.to_le_bytes())]);
    saved();

    state.storage().set_excluded_apps(&[me.to_uppercase()], 1).unwrap();
    clipboard.put(&[text("제외 앱")]);
    ignored();
    state.storage().set_excluded_apps(&[], 2).unwrap();

    state.paused.store(true, Ordering::Relaxed);
    clipboard.put(&[text("일시정지")]);
    ignored();
    state.paused.store(false, Ordering::Relaxed);

    // 다른 프로그램이 60ms 동안 클립보드를 잡고 있어도 놓치지 않는다.
    clipboard.put_and_hold(&[text("잠깐 잡힘")], Duration::from_millis(60));
    saved();

    assert_eq!(state.storage().query("비밀", Filter::All, 9, 0).unwrap().len(), 0);
    drop(watcher);
    clipboard.put(&[text("종료 후")]);
    ignored();
}
```

- [ ] **Step 3: 실패 확인.** `cargo test --test capture` → `Watcher`가 없어 컴파일 실패
- [ ] **Step 4: 구현.**
  - 스레드가 `STATIC` 클래스의 메시지 전용 창(`HWND_MESSAGE`)을 만들고 리스너를 등록한다. `WM_CLIPBOARDUPDATE`는 큐에 들어오는 메시지이므로 창 함수 없이 `GetMessageW` 루프에서 처리하고, `WM_APP`을 받으면 끝낸다(이 PC에서 확인함). 등록 결과는 채널로 `start`에 돌려준다.
  - 한 번의 처리 순서: 소유 창과 활성 창의 exe 확인 → `allows_capture` → 클립보드 열기(20ms 간격 최대 5회) → `has_private_marker` → `CF_UNICODETEXT`, `HTML Format`, 텍스트가 비었을 때만 `PNG` 다음 `CF_DIB` 읽기 → 클립보드 닫기 → `capture::save`. 해석과 저장은 클립보드를 닫은 뒤에 한다.
  - 읽기 전에 `GlobalSize`로 크기를 확인한다. 텍스트는 2MB(UTF-16), 이미지는 256MB보다 크면 복사하지 않는다.
  - `CanIncludeInClipboardHistory`는 값이 0이거나 읽을 수 없으면 민감 표시로 본다. 제외 목록 조회에 실패하면 저장하지 않는다.
  - 한 번의 처리를 `catch_unwind`로 감싼다. 오류는 내용 없이 종류만 `eprintln!`으로 남긴다.
- [ ] **Step 5: 통과 확인.** `cargo test --test capture` → 1 passed. 세 번 연속 실행해 모두 통과하는지 본다.
- [ ] **Step 6: 커밋.** `feat: watch the clipboard`

### Task 7: 앱에 연결하고 실제로 확인

**Files:**
- Create: `src-tauri/src/commands/mod.rs`, `src-tauri/src/commands/history.rs`, `src/types/ipc.ts`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`, `src/App.tsx`

**Interfaces:**
- Produces:
  - 명령 `query_history(text: String, filter: Filter, limit: u32, offset: u32) -> Result<Vec<ClipboardItemDto>, String>`(`limit`은 최대 200)
  - 이벤트 `clipboard:updated`(내용 없이 항목 id만)
  - `src/types/ipc.ts`의 `ContentType`, `Filter`, `ClipboardItemDto`

- [ ] **Step 1: 연결.** `lib.rs`에서 `Arc<AppState>`와 `Watcher`를 `manage`하고, 저장될 때 이벤트를 보낸다. 감시를 시작하지 못하면 알리고 종료한다.
- [ ] **Step 2: 확인용 화면.** `App.tsx`는 최근 50개의 유형, 가린 미리보기, 출처 앱을 보여주는 단순 목록이다. 이벤트를 받으면 다시 읽는다. M5에서 새 화면으로 바꾼다.
- [ ] **Step 3: 내용 보안 정책.** `tauri.conf.json`의 `csp`를 `default-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost`로 바꾸고, 개발 서버용 `devCsp`는 `null`로 둔다.
- [ ] **Step 4: 전체 확인.** `npm run build`와 `cargo test`를 동시에 실행한 뒤 `cargo clippy --all-targets -- -D warnings`를 실행한다. Expected: 단위 테스트 49개와 통합 테스트 1개 통과, 나머지는 종료 코드 0
- [ ] **Step 5: 실제 앱 확인.** 사용자 터미널에서 앱을 실행하고, **사용자가 직접** 문장, URL, JSON, 색상, 화면 캡처(`Win+Shift+S`)를 복사해 목록에 맞는 유형으로 나오는지 확인한다. 제외 앱을 고르는 화면은 M6에 생기므로, 이 동작은 통합 테스트로 확인한다.
- [ ] **Step 6: 유휴 CPU 확인.** 아무것도 복사하지 않는 60초 동안 `cliprefine.exe`의 CPU 시간 증가를 잰다. Expected: 0.1초 이하
- [ ] **Step 7: 커밋.** `feat: capture the clipboard while the app runs`

## M2에서 하지 않는 것

정제와 Diff(M3), 단축키·트레이·붙여넣기와 자기 복사 무시(M4), 완성된 화면과 `Ctrl+R` 보기(M5), 제외 앱과 보관 설정 화면(M6). 그래서 M2의 앱은 창을 닫으면 수집도 멈춘다.

## 최종 검토에서 다음 단계로 미룬 것

- **M3 전:** URL 여러 줄, 로그, SQL처럼 줄이 의미 있는 글이 `rich_text`로 분류된다. 줄을 합치기 전에 `has_line_structure`를 보강한다.
- **M4:** 앱이 두 개 실행되면 둘 다 수집하고, 두 번째 앱의 `sweep`이 첫 번째 앱이 막 쓴 이미지 파일을 지울 수 있다. 하나만 실행되게 한다.
- **M5:** 개발 모드(StrictMode)에서만 생기는 목록 새로고침 경합이 있다. 화면을 새로 만들 때 없앤다. 썸네일을 보여주려면 CSP에 `img-src`가 필요하다.
- **M6:** 클립보드 소유 프로그램의 이름을 읽을 수 없으면 제외 앱인지 확인하지 못한다. 제외 목록이 있을 때는 저장하지 않게 한다.
- 따옴표 없는 여러 단어 비밀번호(`password: correct horse`)는 첫 단어만 가려진다.
- `PNG`를 읽지 못하면 `CF_DIB`로, 텍스트를 읽지 못하면 이미지로 대신 저장하지 않는다.
