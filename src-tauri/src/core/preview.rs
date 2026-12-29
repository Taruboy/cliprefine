//! Describes one item for the preview pane, with its secrets hidden.

use crate::core::images;
use crate::core::refiner::{self, Source};
use crate::core::sensitive;
use crate::core::storage::StoredItem;
use crate::dto::ItemPreviewDto;

/// Secrets are masked before the comparison, so that no piece of it can show one.
pub fn build(stored: StoredItem, reveal: bool) -> ItemPreviewDto {
    let item = stored.item;
    let mut preview = ItemPreviewDto {
        id: stored.id,
        content_type: item.content_type,
        raw_text: None,
        image_path: item.image_path.map(|_| images::address("full", stored.id)),
        default_refined_text: None,
        diff_segments: Vec::new(),
        actions: Vec::new(),
        is_sensitive: false,
    };
    let Some(raw) = item.raw_text else {
        return preview;
    };
    let source = Source {
        content_type: item.content_type,
        text: &raw,
        has_html: item.html_text.is_some(),
    };
    let secrets = sensitive::find(&raw, item.content_type);
    let show = |text: String| {
        if reveal || secrets.is_empty() {
            return text;
        }
        let hidden = sensitive::find_in_refined(&text, item.content_type, &raw, &secrets);
        sensitive::mask(&text, &hidden)
    };
    preview.is_sensitive = !secrets.is_empty();
    preview.actions = refiner::actions(source);
    let shown = show(raw.clone());
    if let Some(refined) = refiner::refine_default(source).map(show) {
        preview.diff_segments = refiner::diff(&shown, &refined);
        preview.default_refined_text = Some(refined);
    }
    preview.raw_text = Some(shown);
    preview
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::derive::derive;
    use crate::core::storage::NewItem;
    use crate::dto::DiffKind;

    fn stored(text: &str, has_html: bool) -> StoredItem {
        let derived = derive(text, has_html);
        StoredItem {
            id: 1,
            item: NewItem {
                content_hash: "h".into(),
                content_type: derived.content_type,
                raw_text: Some(text.into()),
                html_text: has_html.then(|| "<b>글</b>".into()),
                image_path: None,
                thumb_path: None,
                preview_snippet: derived.preview_snippet,
                metadata_json: derived.metadata_json,
                has_refinement: derived.has_refinement,
                is_sensitive: derived.is_sensitive,
                byte_size: text.len() as i64,
                source_app_name: None,
                source_app_exe: None,
            },
            is_pinned: false,
            use_count: 1,
            created_at: 1,
            last_used_at: 1,
        }
    }

    #[test]
    fn hidden_previews_never_contain_the_secret() {
        for text in [
            "password=hunter2\n\n\n\n다음",
            "https://a.com/?utm_source=x&token=hunter2",
            r#"{"password":"hunter2","n":1}"#,
            "  xY9#hunter2  ",
            "비밀번호 hunter2\r\n\r\n\r\n\r\n끝",
            "-----BEGIN PRIVATE KEY-----\nhunter2\n-----END PRIVATE KEY-----\n",
        ] {
            let hidden = serde_json::to_string(&build(stored(text, false), false)).unwrap();
            assert!(!hidden.contains("hunter2"), "{text}");
            assert!(hidden.contains("••••••••") && hidden.contains(r#""is_sensitive":true"#));
            let shown = build(stored(text, false), true);
            assert_eq!(shown.raw_text.as_deref(), Some(text));
            assert!(
                shown.default_refined_text.unwrap().contains("hunter2"),
                "{text}"
            );
        }
    }

    #[test]
    fn preview_describes_the_refinement() {
        let p = build(stored("https://a.com/?utm_source=x&id=1", false), false);
        assert_eq!(
            p.default_refined_text.as_deref(),
            Some("https://a.com/?id=1")
        );
        assert_eq!(p.diff_segments.len(), 3);
        assert!(p.actions[0].is_default && !p.is_sensitive);
        let p = build(stored("글", false), false);
        assert!(p.default_refined_text.is_none() && p.diff_segments.is_empty());
        let p = build(stored("글", true), false);
        assert_eq!(p.default_refined_text.as_deref(), Some("글"));
        assert!(p.diff_segments.len() == 1 && p.diff_segments[0].kind == DiffKind::Equal);
        assert!(p.image_path.is_none());
        let mut image = stored("", false);
        (image.item.raw_text, image.item.image_path) = (None, Some("i.bin".into()));
        assert_eq!(
            build(image, false).image_path.as_deref(),
            Some("http://clip-image.localhost/full/1")
        );
    }

    #[test]
    fn reshaped_and_repeated_secrets_stay_hidden() {
        for text in [
            r#"{"password":["hunter2","x"]}"#,
            r#"{"token":{"value":"hunter2"}}"#,
            "password=hunter2\n\n\n\n다시 hunter2",
        ] {
            let hidden = serde_json::to_string(&build(stored(text, false), false)).unwrap();
            assert!(!hidden.contains("hunter2"), "{text}");
        }
    }
}
