# ClipRefine

**A clipboard history for Windows that cleans up what you copied before you paste it.** Find something you copied earlier, strip the tracking parameters from a link or the broken line breaks from a PDF, and paste it straight into the window you were using.

[Website (Korean)](https://taruboy.github.io/cliprefine/) | [Download](https://github.com/Taruboy/cliprefine/releases/latest) | [한국어](README.md)

> The app and its installer are in Korean only for now.

![Opening ClipRefine with Alt+V and pasting a link without its tracking parameters](docs/images/url.gif)

## What it does

- Keeps what you copy: text, formatted text, links, JSON, colors, timestamps and images.
- Shows what will change before you paste. Removed parts are red and added parts are green.
- Never changes the original. `Enter` pastes it as it was, `Shift+Enter` pastes the cleaned-up version.
- Masks passwords and API keys that it recognizes. `Ctrl+R` shows them for a moment.

| You copied | What it can do (default in bold) |
| --- | --- |
| Link | **Remove tracking parameters**, Markdown link, readable address |
| Formatted text | **Remove formatting** or **join lines** (for text broken into lines, as in PDFs), fewer blank lines |
| Plain text | **Clean up whitespace**, join lines, upper case, lower case, camelCase/snake_case, decode Base64 |
| JSON | **Pretty-print**, minify, unescape |
| Color | **HEX/RGB**, HSL, HEX without # |
| Timestamp | **Local time**, ISO 8601 UTC |

## Install

Windows 10 or 11, 64-bit. No administrator rights needed.

1. Download the file ending in `x64-setup.exe` from the [latest release](https://github.com/Taruboy/cliprefine/releases/latest) and run it.
2. If Windows shows "Windows protected your PC", choose **More info**, then **Run anyway**. The installer is not code-signed yet.
3. Copy some text and press `Alt+V`.

## Keys

| Key | Action |
| --- | --- |
| `Alt+V` | Open (can be changed in the settings) |
| `Enter` | Paste the original |
| `Shift+Enter` | Paste the cleaned-up version |
| `Ctrl+Enter` | Paste as plain text |
| `Alt+1` to `Alt+9` | Paste the item with that number |
| `Ctrl+C` | Copy without pasting |
| `Tab` or `Ctrl+K` | Show all actions |
| `Ctrl+1` to `Ctrl+6` | Show all, links, code/JSON, colors, images or pinned items |
| `Ctrl+D` | Pin or unpin |
| `Ctrl+R` | Show or mask secrets |
| `Ctrl+\` | Fold or unfold the preview |
| `Delete` | Delete |
| `Ctrl+,` | Settings |
| `Esc` | Clear the search or close |

## Privacy

- ClipRefine has no feature that sends what you copy over the network, and needs no account.
- The history is stored encrypted (SQLCipher) in `%LOCALAPPDATA%\ClipRefine`. Its key is protected by your Windows account (DPAPI).
- Content that password managers mark as sensitive is never stored. You can exclude more apps in the settings.
- It cannot recognize every password. A password made of ordinary words, copied without a label such as `password:`, is not masked.
- It cannot protect the history from other programs that run under your Windows account.

## Build from source

You need [Node.js](https://nodejs.org/) 22 or later, stable [Rust](https://rustup.rs/), the "Desktop development with C++" workload of the Visual Studio Build Tools, and [Strawberry Perl](https://strawberryperl.com/) to build OpenSSL.

```powershell
git clone https://github.com/Taruboy/cliprefine.git
cd cliprefine
npm ci
$env:OPENSSL_SRC_PERL = "C:/Strawberry/perl/bin/perl.exe"
npm run tauri build
```

The installer ends up in `src-tauri/target/release/bundle/nsis`. The first build takes about 15 minutes longer because of OpenSSL.

## License

[MIT](LICENSE). The licenses of SQLCipher, which the installer contains, and of Pretendard, the font of the website, are in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
