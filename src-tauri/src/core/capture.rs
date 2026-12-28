//! Turns one clipboard snapshot into a history item.

use image::RgbaImage;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::core::derive::derive;
use crate::core::images;
use crate::core::storage::{NewItem, StorageError};
use crate::dto::ContentType;
use crate::state::AppState;

const MAX_TEXT_BYTES: usize = 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// What the clipboard held, independent of how Windows delivers it.
#[derive(Default)]
pub struct Snapshot {
    pub text: Option<String>,
    /// The whole `HTML Format` payload, kept as is so that it can be pasted back unchanged.
    pub html: Option<String>,
    pub image: Option<RgbaImage>,
    pub source_exe: Option<String>,
}

/// Returns the item's id, or `None` when there is nothing to keep or it is too large.
pub fn save(state: &AppState, snapshot: Snapshot, now: i64) -> Result<Option<i64>, StorageError> {
    let text = snapshot.text.filter(|text| !text.trim().is_empty());
    let (mut item, image) = if let Some(text) = text {
        if text.len() > MAX_TEXT_BYTES {
            return Ok(None);
        }
        let html = snapshot
            .html
            .filter(|html| !html.is_empty() && html.len() <= MAX_TEXT_BYTES);
        (text_item(text, html), None)
    } else if let Some(image) = snapshot.image {
        let Some(image) = images::encode(&image, MAX_IMAGE_BYTES)? else {
            eprintln!("an image was too large to keep");
            return Ok(None);
        };
        (image_item(&image), Some(image))
    } else {
        return Ok(None);
    };
    item.source_app_name = snapshot.source_exe.as_deref().map(app_name);
    item.source_app_exe = snapshot.source_exe;

    // Held until the end, so that no removal can come between the image files and their item.
    let storage = state.storage();
    if let Some(image) = &image {
        state.images.write(image)?;
    }
    let id = storage.upsert(&item, now)?;
    if let Err(e) = state.prune(&storage, now) {
        eprintln!("old items were not removed: {e}");
    }
    Ok(Some(id))
}

fn text_item(text: String, html: Option<String>) -> NewItem {
    let derived = derive(&text, html.is_some());
    NewItem {
        content_hash: hash("text", text.as_bytes()),
        content_type: derived.content_type,
        html_text: html,
        image_path: None,
        thumb_path: None,
        preview_snippet: derived.preview_snippet,
        metadata_json: derived.metadata_json,
        has_refinement: derived.has_refinement,
        is_sensitive: derived.is_sensitive,
        byte_size: text.len() as i64,
        raw_text: Some(text),
        source_app_name: None,
        source_app_exe: None,
    }
}

fn image_item(image: &images::EncodedImage) -> NewItem {
    let (width, height) = (image.width, image.height);
    NewItem {
        content_hash: hash("image", image.hash.as_bytes()),
        content_type: ContentType::Image,
        raw_text: None,
        html_text: None,
        image_path: Some(image.image_file()),
        thumb_path: Some(image.thumb_file()),
        preview_snippet: format!("이미지 {width}×{height}"),
        metadata_json: json!({ "width": width, "height": height }).to_string(),
        has_refinement: false,
        is_sensitive: false,
        byte_size: image.byte_size,
        source_app_name: None,
        source_app_exe: None,
    }
}

/// The kind keeps a text from ever sharing a hash with an image.
fn hash(kind: &str, content: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind);
    hasher.update([0]);
    hasher.update(content);
    images::hex(&hasher.finalize())
}

fn app_name(exe: &str) -> String {
    match exe.rsplit_once('.') {
        Some((name, extension)) if extension.eq_ignore_ascii_case("exe") => name.to_owned(),
        _ => exe.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::storage::Storage;

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), 0).unwrap().0;
        (dir, state)
    }

    fn copy(state: &AppState, text: &str, now: i64) -> i64 {
        let snapshot = Snapshot {
            text: Some(text.into()),
            ..Default::default()
        };
        save(state, snapshot, now).unwrap().unwrap()
    }

    fn picture(width: u32) -> Snapshot {
        Snapshot {
            image: Some(RgbaImage::from_pixel(
                width,
                1,
                image::Rgba([255, 0, 0, 255]),
            )),
            ..Default::default()
        }
    }

    #[test]
    fn stores_the_original_and_shows_a_masked_preview() {
        let (_d, s) = state();
        let id = copy(&s, "password=hunter2", 1);
        let got = s.storage().get(id).unwrap().unwrap().item;
        assert_eq!(got.raw_text.as_deref(), Some("password=hunter2"));
        assert_eq!(got.preview_snippet, "password=••••••••");
        assert!(got.is_sensitive && !got.has_refinement);
        assert_eq!(got.byte_size, 16);
        let id = copy(&s, "비밀번호: hunter2\n다시 hunter2 입력", 2);
        let shown = s.storage().get(id).unwrap().unwrap().item.preview_snippet;
        assert_eq!(shown, "비밀번호: •••••••• 다시 •••••••• 입력");
        let id = copy(&s, "https://a.com/?utm_source=x", 2);
        assert!(s.storage().get(id).unwrap().unwrap().item.has_refinement);
    }

    #[test]
    fn text_wins_over_an_image_and_records_its_source() {
        let (_d, s) = state();
        let snapshot = Snapshot {
            text: Some("셀 값".into()),
            source_exe: Some("EXCEL.EXE".into()),
            ..picture(2)
        };
        let id = save(&s, snapshot, 1).unwrap().unwrap();
        let got = s.storage().get(id).unwrap().unwrap().item;
        assert_eq!(got.content_type, ContentType::PlainText);
        assert_eq!(
            (
                got.source_app_name.as_deref(),
                got.source_app_exe.as_deref()
            ),
            (Some("EXCEL"), Some("EXCEL.EXE"))
        );
        assert!(got.image_path.is_none());
    }

    #[test]
    fn blank_text_falls_back_to_the_image() {
        let (_d, s) = state();
        let id = save(
            &s,
            Snapshot {
                text: Some(" \r\n".into()),
                ..picture(2)
            },
            1,
        )
        .unwrap()
        .unwrap();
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
        let sized = |n| Snapshot {
            text: Some("a".repeat(n)),
            ..Default::default()
        };
        assert!(save(&s, sized(1_048_576), 1).unwrap().is_some());
        assert_eq!(save(&s, sized(1_048_577), 1).unwrap(), None);
    }

    #[test]
    fn oversized_html_is_dropped_but_the_text_is_kept() {
        let (_d, s) = state();
        let snapshot = Snapshot {
            text: Some("본문".into()),
            html: Some("a".repeat(1_048_577)),
            ..Default::default()
        };
        let id = save(&s, snapshot, 1).unwrap().unwrap();
        assert!(
            s.storage()
                .get(id)
                .unwrap()
                .unwrap()
                .item
                .html_text
                .is_none()
        );
    }

    #[test]
    fn expired_images_lose_their_files_and_can_be_copied_again() {
        let (_d, s) = state();
        let day = 86_400_000;
        let id = save(&s, picture(3), 0).unwrap().unwrap();
        let file = s
            .storage()
            .get(id)
            .unwrap()
            .unwrap()
            .item
            .image_path
            .unwrap();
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
        assert_eq!(
            std::fs::read_dir(dir.path().join("images"))
                .unwrap()
                .count(),
            2
        );
    }

    #[test]
    fn opening_describes_older_items_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = text_item("https://a.com/?utm_source=x".into(), None);
        old.has_refinement = false;
        let storage = Storage::open(dir.path()).unwrap().storage;
        let id = storage.upsert(&old, 1).unwrap();
        drop(storage);
        let (s, _) = AppState::open(dir.path(), 2).unwrap();
        assert!(s.storage().get(id).unwrap().unwrap().item.has_refinement);
    }
}
