//! Puts a stored item into the form that gets pasted.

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

    let mut formats = vec![(named_format(OWN_ITEM), vec![1])];
    if item.is_sensitive {
        // Windows keeps the item out of its own history and off other devices.
        for name in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            formats.push((named_format(name), 0_u32.to_le_bytes().to_vec()));
        }
    }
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
    let text = refined.map_or(raw, |r| r.replace("\r\n", "\n").replace('\n', "\r\n"));
    let units = text.encode_utf16().chain([0]);
    formats.push((CF_UNICODETEXT, units.flat_map(u16::to_le_bytes).collect()));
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

/// `PNG` keeps transparency. Programs that do not know it read the bitmap.
fn image_formats(state: &AppState, file: &str) -> Option<Formats> {
    let png = state.images.load(file).ok()?;
    let dib = images::to_dib(&images::decode_png(&png)?).ok()?;
    Some(vec![(named_format("PNG"), png), (CF_DIB, dib)])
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
