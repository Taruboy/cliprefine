# ClipRefine

**복사한 글을 다듬어서 붙여넣는 Windows 클립보드 앱이에요.** 전에 복사한 것을 찾고, 링크의 추적 정보나 어긋난 줄바꿈을 지운 뒤 쓰던 창에 바로 붙여넣어요.

[소개 페이지](https://taruboy.github.io/cliprefine/) | [내려받기](https://github.com/Taruboy/cliprefine/releases/latest) | [English](README.en.md)

![링크를 복사한 뒤 Alt+V로 열고, 추적 정보를 지워 메일에 붙여넣는 모습](docs/images/url.gif)

## 할 수 있는 일

| | |
| --- | --- |
| **PDF에서 복사한 글을 한 문단으로**<br>줄 끝마다 끊긴 글을 이어 줘요. 붙여넣기 전에 바뀌는 부분을 보여 줘요. | ![줄바꿈이 어긋난 글을 한 문단으로 붙여넣는 모습](docs/images/pdf.gif) |
| **필요한 모양으로 골라서**<br>`Tab`을 누르면 이 내용에 할 수 있는 작업만 나와요. | ![색상 코드를 HSL로 바꿔 붙여넣는 모습](docs/images/color.gif) |
| **기억나는 몇 글자로 찾기**<br>열자마자 입력하면 바로 찾아요. | ![두 글자를 입력해 예전에 복사한 글을 찾는 모습](docs/images/search.gif) |
| **비밀번호는 가려서**<br>비밀번호와 API 키를 알아보고 가려요. `Ctrl+R`로 잠깐 볼 수 있어요. | ![가려진 비밀번호를 잠깐 보는 모습](docs/images/secret.gif) |

## 설치하기

Windows 10과 11(64비트)에서 쓸 수 있어요. 관리자 권한은 필요 없고, 앱 화면은 한국어예요.

1. [최신 버전](https://github.com/Taruboy/cliprefine/releases/latest)에서 `x64-setup.exe`로 끝나는 파일을 받아 실행해요.
2. "Windows의 PC 보호" 창이 뜨면 **추가 정보**를 누르고 **실행**을 눌러요. 아직 코드 서명을 하지 않아서 나오는 창이에요.
3. 아무 글이나 복사하고 `Alt+V`를 눌러요.

지울 때는 Windows 설정의 앱 목록에서 제거해요. 제거 창에서 **애플리케이션 데이터 삭제하기**를 고르면 저장된 기록도 함께 지워요.

## 사용하는 법

1. 평소처럼 `Ctrl+C`로 복사해요. ClipRefine이 알아서 모아 둬요.
2. 붙여넣을 곳에서 `Alt+V`를 눌러요.
3. 화살표로 고르거나 글자를 입력해서 찾아요.
4. `Enter`는 원본 그대로, `Shift+Enter`는 다듬어서 붙여넣어요.

원본은 다듬은 뒤에도 그대로 남아 있어서 언제든 다시 쓸 수 있어요.

### 단축키

| 키 | 하는 일 |
| --- | --- |
| `Alt+V` | 열기 (설정에서 바꿀 수 있어요) |
| `Enter` | 원본 그대로 붙여넣기 |
| `Shift+Enter` | 다듬어서 붙여넣기 |
| `Ctrl+Enter` | 서식 없이 텍스트만 붙여넣기 |
| `Alt+1` ~ `Alt+9` | 번호에 해당하는 항목 붙여넣기 |
| `Ctrl+C` | 붙여넣지 않고 복사만 하기 |
| `↑` `↓` 또는 `Ctrl+P` `Ctrl+N` | 항목 고르기 |
| `Tab` 또는 `Ctrl+K` | 작업 목록 열기 |
| `Ctrl+1` ~ `Ctrl+6` | 전체, URL, 코드/JSON, 색상, 이미지, 고정만 보기 |
| `Ctrl+D` | 고정하거나 고정 풀기 |
| `Ctrl+R` | 가려진 부분 보기, 다시 가리기 |
| `Ctrl+\` | 미리보기 접기, 펴기 |
| `Delete` | 삭제 |
| `Ctrl+,` | 설정 |
| `Esc` | 검색을 지우거나 창 닫기 |

작업 표시줄 오른쪽의 ClipRefine 아이콘을 마우스 오른쪽 버튼으로 누르면 수집을 잠시 멈출 수 있어요.

### 다듬는 방법

굵게 쓴 것이 `Shift+Enter`로 하는 기본 작업이에요. 나머지는 `Tab`으로 골라요.

| 복사한 것 | 할 수 있는 작업 |
| --- | --- |
| 링크 | **추적 정보 제거**, 마크다운 링크, 주소를 읽기 쉽게 |
| 서식 있는 글 | **서식 제거** 또는 **줄 합치기**(PDF처럼 줄이 끊긴 글), 빈 줄 줄이기 |
| 일반 글 | **공백 정리**, 줄 합치기, 대문자로, 소문자로, camelCase/snake_case, Base64 풀기 |
| JSON | **보기 좋게 정리**, 한 줄로, 이스케이프 풀기 |
| 색상 | **HEX/RGB 변환**, HSL로, # 없는 HEX |
| 타임스탬프 | **현지 시각**, ISO 8601 UTC |

## 개인정보

- 복사한 내용을 인터넷으로 보내는 기능이 없어요. 계정도 필요 없어요.
- 기록은 `%LOCALAPPDATA%\ClipRefine`에 암호화해서 저장해요(SQLCipher). 여는 열쇠는 Windows가 내 계정으로 보호해요(DPAPI).
- 비밀번호 관리자 등이 민감하다고 표시한 내용은 저장하지 않아요. 설정에서 저장하지 않을 앱을 더할 수도 있어요.
- 기본으로 30일, 1,000개까지 보관하고 오래된 것부터 지워요. 고정한 항목은 계속 남아요.

미리 알아 두세요.

- 비밀번호를 모두 알아보지는 못해요. 예를 들어 `password:` 같은 말 없이 평범한 단어만 복사하면 가려지지 않아요. 그런 앱은 저장하지 않을 앱에 넣어 주세요.
- 내 Windows 계정으로 실행되는 다른 프로그램까지 막아 주지는 못해요.
- 1MB가 넘는 글과 10MB가 넘는 이미지는 저장하지 않아요.

## 직접 빌드하기

필요한 것은 이래요.

- [Node.js](https://nodejs.org/) 22 이상
- [Rust](https://rustup.rs/) (안정 버전)
- Visual Studio Build Tools의 "C++를 사용한 데스크톱 개발"
- [Strawberry Perl](https://strawberryperl.com/): 암호화에 쓰는 OpenSSL을 빌드할 때만 필요해요.

PowerShell에서 실행해요.

```powershell
git clone https://github.com/Taruboy/cliprefine.git
cd cliprefine
npm ci
$env:OPENSSL_SRC_PERL = "C:/Strawberry/perl/bin/perl.exe"
npm run tauri build
```

설치 파일은 `src-tauri/target/release/bundle/nsis`에 생겨요. 처음에는 OpenSSL을 빌드하느라 15분쯤 더 걸려요.

| 명령 | 하는 일 |
| --- | --- |
| `npm run tauri dev` | 개발용으로 실행 |
| `npm test` | 화면 테스트 |
| `cargo test` (`src-tauri`에서) | Rust 테스트 |
| `npm run site` | 소개 페이지 열기 |

### 코드 구조

| 위치 | 내용 |
| --- | --- |
| `src/` | 화면 (React, TypeScript, Tailwind CSS) |
| `src-tauri/src/core/` | 수집, 종류 알아보기, 다듬기, 비밀번호 찾기, 암호화 저장 (Rust) |
| `src-tauri/src/` | 창, 단축키, 트레이 (Tauri 2) |
| `site/` | 소개 페이지. 데모는 실제 앱 화면을 그대로 써요. |
| `docs/` | 명세서와 설계 문서 |

## 참여하기

버그나 바라는 점은 [이슈](https://github.com/Taruboy/cliprefine/issues)에 남겨 주세요. 복사한 내용이 필요한 버그라면 비밀번호나 개인 정보는 빼고 비슷한 예시로 바꿔서 올려 주세요.

코드를 고쳤다면 `npm test`, `cargo test`, `cargo clippy`, `cargo fmt`가 모두 통과하는지 확인하고 풀 리퀘스트를 보내 주세요.

## 라이선스

[MIT](LICENSE). 설치 파일에 들어 있는 SQLCipher와 소개 페이지에 쓴 글꼴 Pretendard의 라이선스는 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)에 있어요.
