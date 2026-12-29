//! Puts a stored item into the form that gets pasted, and pastes it into another window.

use std::cell::Cell;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_1, VK_9, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use crate::core::clipboard::{CF_DIB, CF_UNICODETEXT, OWN_ITEM, named_format};
use crate::core::images;
use crate::core::refiner::{self, Source};
use crate::dto::PasteMode;
use crate::state::AppState;

/// Clipboard formats with their contents, in the order they are written.
pub type Formats = Vec<(u32, Vec<u8>)>;

/// The original never changes: refining happens on the way out.
pub fn formats(state: &AppState, id: i64, mode: &PasteMode) -> Result<Formats, String> {
    const NOT_USABLE: &str = "이 항목에는 쓸 수 없는 정제입니다.";
    let stored = state.storage().get(id).map_err(|e| e.to_string())?;
    let item = stored.ok_or("항목을 찾을 수 없습니다.")?.item;

    let mut formats = marks(item.is_sensitive);
    let Some(raw) = item.raw_text else {
        if matches!(mode, PasteMode::Action { .. }) {
            return Err(NOT_USABLE.into());
        }
        let file = item.image_path.unwrap_or_default();
        formats.extend(image_formats(state, &file).ok_or("이미지를 읽을 수 없습니다.")?);
        return Ok(formats);
    };
    let source = Source {
        content_type: item.content_type,
        text: &raw,
        has_html: item.html_text.is_some(),
    };
    let refined = match mode {
        PasteMode::SmartDefault => refiner::refine_default(source),
        PasteMode::Action { action_id } => {
            Some(refiner::refine(source, action_id).ok_or(NOT_USABLE)?)
        }
        PasteMode::Raw | PasteMode::PlainText | PasteMode::CopyOnly => None,
    };
    // Older input boxes show lines that end with a bare `\n` as one line.
    let text = refined.map_or(raw, windows_lines);
    formats.push((CF_UNICODETEXT, utf16(&text)));
    if matches!(mode, PasteMode::Raw | PasteMode::CopyOnly)
        && let Some(html) = item.html_text
    {
        formats.push((
            named_format("HTML Format"),
            format!("{html}\0").into_bytes(),
        ));
    }
    Ok(formats)
}

/// Text that the user selected in a revealed item. On its own it may no longer look like a secret.
pub fn secret_formats(text: String) -> Formats {
    let mut formats = marks(true);
    formats.push((CF_UNICODETEXT, utf16(&windows_lines(text))));
    formats
}

/// Tells other programs, and our own watcher, how to treat what follows.
fn marks(is_sensitive: bool) -> Formats {
    let mut marks = vec![(named_format(OWN_ITEM), vec![1])];
    if is_sensitive {
        // Windows keeps the item out of its own history and off other devices.
        for name in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            marks.push((named_format(name), 0_u32.to_le_bytes().to_vec()));
        }
    }
    marks
}

fn windows_lines(text: String) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn utf16(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

/// `PNG` keeps transparency. Programs that do not know it read the bitmap.
fn image_formats(state: &AppState, file: &str) -> Option<Formats> {
    let png = state.images.load(file).ok()?;
    let dib = images::to_dib(&images::decode_png(&png)?).ok()?;
    Some(vec![(named_format("PNG"), png), (CF_DIB, dib)])
}

/// Makes `target` the active window, unless that is no longer wanted. Returns whether it is.
pub fn focus(target: HWND, is_wanted: impl Fn() -> bool) -> bool {
    // A held Enter repeats, and a double tap presses it again. In a chat window either of them
    // would send the message.
    let (limit, quiet) = (Duration::from_secs(1), Duration::from_millis(150));
    if !stays_up(limit, quiet, || is_choosing(is_down)) || !is_wanted() {
        return false;
    }
    // SAFETY: no pointers are involved, and a closed window only makes the call fail.
    let _ = unsafe { SetForegroundWindow(target) };
    wait_until(Duration::from_millis(300), || is_active(target))
}

/// A held key goes on repeating in whichever window comes next.
pub fn wait_for_escape() {
    wait_until(Duration::from_secs(1), || !is_down(VK_ESCAPE));
}

/// Presses Ctrl+V, but only while `target` is active: anything else could receive a secret.
/// Windows does not tell when a program with higher rights ignores the keys.
pub fn paste_into(target: HWND) -> bool {
    if !is_active(target) {
        return false;
    }
    let inputs: Vec<INPUT> = paste_keys(is_down)
        .into_iter()
        .map(|(key, up)| key_event(key, up))
        .collect();
    // SAFETY: the size is that of one element.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

fn is_active(window: HWND) -> bool {
    // SAFETY: no pointers are involved.
    unsafe { GetForegroundWindow() == window }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no pointers are involved. The highest bit tells whether the key is down.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Whether a key that chooses an item is down: Enter, or a digit together with Alt.
fn is_choosing(is_down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    let digits = (VK_1.0..=VK_9.0).map(VIRTUAL_KEY);
    digits.chain([VK_RETURN]).any(is_down)
}

/// Keys to press, or to release when the second value is true. Modifiers that are still held
/// from choosing the item would turn Ctrl+V into another shortcut.
fn paste_keys(is_down: impl Fn(VIRTUAL_KEY) -> bool) -> Vec<(VIRTUAL_KEY, bool)> {
    let modifiers = [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ];
    let held = modifiers.into_iter().filter(|key| is_down(*key));
    let mut keys: Vec<_> = held.map(|key| (key, true)).collect();
    keys.extend([
        (VK_CONTROL, false),
        (VK_V, false),
        (VK_V, true),
        (VK_CONTROL, true),
    ]);
    keys
}

fn key_event(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if [VK_RCONTROL, VK_RMENU, VK_LWIN, VK_RWIN].contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    // SAFETY: no pointers are involved.
    let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan as u16,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Waits until a key has been up for all of `quiet`.
fn stays_up(limit: Duration, quiet: Duration, is_down: impl Fn() -> bool) -> bool {
    let up_since = Cell::new(None);
    wait_until(limit, || {
        if is_down() {
            up_since.set(None);
            return false;
        }
        let since = up_since.get().unwrap_or_else(Instant::now);
        up_since.set(Some(since));
        since.elapsed() >= quiet
    })
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() >= limit {
            return false;
        }
        sleep(Duration::from_millis(5));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capture::{Snapshot, save};
    use crate::core::images::{decode_dib, decode_png};
    use crate::dto::PasteOutcome;
    use image::{Rgba, RgbaImage};

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        (dir, state)
    }

    fn copied(state: &AppState, text: &str, has_html: bool) -> i64 {
        let snapshot = Snapshot {
            text: Some(text.into()),
            html: has_html.then(|| HTML.into()),
            ..Default::default()
        };
        save(state, snapshot, 1).unwrap().unwrap()
    }

    const HTML: &str = "Version:0.9\r\n<b>굵게</b>";

    fn action(id: &str) -> PasteMode {
        PasteMode::Action {
            action_id: id.into(),
        }
    }

    fn data(formats: &Formats, format: u32) -> Option<&[u8]> {
        let found = formats.iter().find(|(id, _)| *id == format);
        found.map(|(_, data)| data.as_slice())
    }

    fn text_of(formats: &Formats) -> String {
        let data = data(formats, CF_UNICODETEXT).unwrap();
        let units: Vec<u16> = data
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        let (end, text) = units.split_last().unwrap();
        assert_eq!(*end, 0);
        String::from_utf16(text).unwrap()
    }

    #[test]
    fn each_mode_writes_the_right_form() {
        let (_d, s) = state();
        let url = "https://a.com/?utm_source=x&id=1";
        let clean = "https://a.com/?id=1";
        for (text, has_html, mode, expected, with_html) in [
            ("굵게", true, PasteMode::Raw, "굵게", true),
            ("굵게", true, PasteMode::CopyOnly, "굵게", true),
            ("굵게", true, PasteMode::PlainText, "굵게", false),
            ("굵게", true, PasteMode::SmartDefault, "굵게", false),
            (url, false, PasteMode::Raw, url, false),
            (url, false, PasteMode::SmartDefault, clean, false),
            // Nothing to clean, but the formatting must still stay out.
            (clean, true, PasteMode::SmartDefault, clean, false),
            ("hello", false, action("text_upper"), "HELLO", false),
        ] {
            let id = copied(&s, text, has_html);
            let written = formats(&s, id, &mode).unwrap();
            assert_eq!(text_of(&written), expected);
            let html = data(&written, named_format("HTML Format"));
            let expected = with_html.then(|| format!("{HTML}\0").into_bytes());
            assert_eq!(html, expected.as_deref(), "{text}");
        }
    }

    #[test]
    fn an_action_that_does_nothing_is_an_error() {
        let (_d, s) = state();
        let id = copied(&s, "hello", false);
        assert_eq!(
            formats(&s, id, &action("url_clean")).err().unwrap(),
            "이 항목에는 쓸 수 없는 정제입니다."
        );
        assert_eq!(
            formats(&s, 999, &PasteMode::Raw).err().unwrap(),
            "항목을 찾을 수 없습니다."
        );
    }

    #[test]
    fn refined_lines_end_the_windows_way() {
        let (_d, s) = state();
        let id = copied(&s, r#"{"a":1}"#, false);
        let written = formats(&s, id, &PasteMode::SmartDefault).unwrap();
        assert_eq!(text_of(&written), "{\r\n  \"a\": 1\r\n}");
        let mixed = "가\n나\r\n다";
        let id = copied(&s, mixed, false);
        for mode in [PasteMode::Raw, PasteMode::PlainText] {
            assert_eq!(text_of(&formats(&s, id, &mode).unwrap()), mixed);
        }
    }

    #[test]
    fn secrets_stay_out_of_windows_clipboard_history() {
        let (_d, s) = state();
        let order = |text: &str, mode: &PasteMode| {
            let written = formats(&s, copied(&s, text, false), mode).unwrap();
            assert!(written[1..written.len() - 1].iter().all(|f| f.1 == [0; 4]));
            written.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        };
        for mode in [
            PasteMode::Raw,
            PasteMode::SmartDefault,
            PasteMode::PlainText,
            PasteMode::CopyOnly,
            action("text_upper"),
        ] {
            assert_eq!(
                order("password=hunter2", &mode),
                [
                    named_format(OWN_ITEM),
                    named_format("CanIncludeInClipboardHistory"),
                    named_format("CanUploadToCloudClipboard"),
                    CF_UNICODETEXT,
                ]
            );
            assert_eq!(
                order("hello", &mode),
                [named_format(OWN_ITEM), CF_UNICODETEXT]
            );
        }
    }

    #[test]
    fn a_part_of_a_secret_is_as_private_as_the_whole() {
        let written = secret_formats("hunter2\n다음".into());
        assert_eq!(
            written.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [
                named_format(OWN_ITEM),
                named_format("CanIncludeInClipboardHistory"),
                named_format("CanUploadToCloudClipboard"),
                CF_UNICODETEXT,
            ]
        );
        assert!(written[1].1 == [0; 4] && written[2].1 == [0; 4]);
        assert_eq!(text_of(&written), "hunter2\r\n다음");
    }

    #[test]
    fn images_are_written_for_old_and_new_programs() {
        let (_d, s) = state();
        let mut picture = RgbaImage::from_pixel(2, 1, Rgba([255, 0, 0, 255]));
        picture.put_pixel(1, 0, Rgba([0, 0, 0, 0]));
        let snapshot = Snapshot {
            image: Some(picture.clone()),
            ..Default::default()
        };
        let id = save(&s, snapshot, 1).unwrap().unwrap();
        for mode in [
            PasteMode::Raw,
            PasteMode::SmartDefault,
            PasteMode::PlainText,
        ] {
            let written = formats(&s, id, &mode).unwrap();
            let png = decode_png(data(&written, named_format("PNG")).unwrap());
            assert!(png.unwrap() == picture);
            let dib = decode_dib(data(&written, CF_DIB).unwrap()).unwrap();
            assert_eq!(dib.get_pixel(0, 0).0, [255, 0, 0, 255]);
            assert_eq!(dib.get_pixel(1, 0).0, [255, 255, 255, 255]);
        }
        assert!(formats(&s, id, &action("text_upper")).is_err());
    }

    #[test]
    fn held_modifiers_are_released_before_pasting() {
        let paste = [
            (VK_CONTROL, false),
            (VK_V, false),
            (VK_V, true),
            (VK_CONTROL, true),
        ];
        assert_eq!(paste_keys(|_| false), paste);
        let keys = paste_keys(|key| key == VK_RSHIFT || key == VK_LMENU);
        assert_eq!(keys[..2], [(VK_RSHIFT, true), (VK_LMENU, true)]);
        assert_eq!(keys[2..], paste);
    }

    #[test]
    fn keys_that_choose_an_item_are_awaited() {
        for key in [VK_RETURN, VK_1, VK_9] {
            assert!(is_choosing(|k| k == key));
        }
        assert!(!is_choosing(|k| k == VK_LMENU));
    }

    #[test]
    fn a_double_tap_is_over_before_the_focus_moves() {
        let quiet = Duration::from_millis(40);
        let (checks, last_down) = (Cell::new(0), Cell::new(Instant::now()));
        // Down, up for two checks, down again, then up for good.
        let is_down = || {
            checks.set(checks.get() + 1);
            let down = matches!(checks.get(), 1 | 2 | 5);
            if down {
                last_down.set(Instant::now());
            }
            down
        };
        assert!(stays_up(Duration::from_secs(5), quiet, is_down));
        assert!(checks.get() > 5 && last_down.get().elapsed() >= quiet);
        assert!(!stays_up(quiet, quiet, || true));
    }

    #[test]
    fn waiting_ends_when_done_or_out_of_time() {
        assert!(wait_until(Duration::ZERO, || true));
        let start = Instant::now();
        assert!(!wait_until(Duration::from_millis(30), || false));
        assert!(start.elapsed() >= Duration::from_millis(30));
    }

    #[test]
    fn modes_arrive_under_their_ipc_names() {
        let read = |json| serde_json::from_str::<PasteMode>(json).unwrap();
        assert!(matches!(read(r#"{"type":"Raw"}"#), PasteMode::Raw));
        assert!(matches!(
            read(r#"{"type":"Action","action_id":"x"}"#),
            PasteMode::Action { action_id } if action_id == "x"
        ));
        let outcome = serde_json::to_string(&PasteOutcome::Copied).unwrap();
        assert_eq!(outcome, r#""copied""#);
    }
}
