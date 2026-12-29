//! Prints what the website's demos show, made by the same code as in the app:
//! `cargo run --example demo_data > ../site/demo-data.json` (in Git Bash, for UTF-8)

use cliprefine_lib::core::derive::derive;
use cliprefine_lib::core::preview;
use cliprefine_lib::core::refiner::{Source, refine};
use cliprefine_lib::core::storage::{NewItem, StoredItem};
use serde_json::{Map, Value, json};

/// Name, program, whether it was copied with formatting, and the text.
type Sample = (&'static str, &'static str, bool, &'static str);

const SAMPLES: &[Sample] = &[
    (
        "url",
        "Chrome",
        false,
        "https://example.com/shop/keyboard?color=green&utm_source=newsletter&utm_medium=email&fbclid=IwAR2x9QdLm4",
    ),
    (
        "pdf",
        "Acrobat",
        true,
        "회의는 오후 세 시에 시작하고, 자료는 하루 전까지\n공유 폴더에 올려 주세요. 늦는 분은 미리 알려\n주시면 발표 순서를 바꿀게요.",
    ),
    (
        "json",
        "Postman",
        false,
        r#"{"name":"keyboard","price":89000,"tags":["mint","tkl"],"stock":true}"#,
    ),
    ("color", "Figma", false, "#1D5B2A"),
    ("time", "DBeaver", false, "1735344000120"),
    (
        "secret",
        "메모장",
        false,
        "스테이징 서버\npassword: correct horse battery staple",
    ),
    (
        "address",
        "카카오톡",
        false,
        "회의실 예약은 3층 안내 데스크에서 받아요",
    ),
    (
        "spaces",
        "Word",
        false,
        "오늘 할 일을 정리했어요.\n\n\n\n\n내일 할 일은 아래에 적을게요.   ",
    ),
];

fn describe(id: i64, &(name, program, has_html, text): &Sample) -> (String, Value) {
    let derived = derive(text, has_html);
    let source = Source {
        content_type: derived.content_type,
        text,
        has_html,
    };
    let stored = StoredItem {
        id,
        item: NewItem {
            content_hash: String::new(),
            content_type: derived.content_type,
            raw_text: Some(text.into()),
            html_text: has_html.then(String::new),
            image_path: None,
            thumb_path: None,
            preview_snippet: derived.preview_snippet.clone(),
            metadata_json: derived.metadata_json.clone(),
            has_refinement: derived.has_refinement,
            is_sensitive: derived.is_sensitive,
            byte_size: text.len() as i64,
            source_app_name: Some(program.into()),
            source_app_exe: None,
        },
        is_pinned: false,
        use_count: 1,
        created_at: 0,
        last_used_at: 0,
    };
    let preview = preview::build(stored.clone(), false);
    let results: Map<String, Value> = preview
        .actions
        .iter()
        .filter_map(|action| Some((action.id.into(), refine(source, action.id)?.into())))
        .collect();
    let value = json!({
        "item": {
            "id": id,
            "content_type": derived.content_type,
            "preview_snippet": derived.preview_snippet,
            "thumb_path": null,
            "metadata_json": derived.metadata_json,
            "has_refinement": derived.has_refinement,
            "is_sensitive": derived.is_sensitive,
            "source_app_name": program,
            "source_app_exe": null,
            "is_pinned": false,
        },
        "text": text,
        "preview": preview,
        "revealed": preview::build(stored, true),
        "results": results,
    });
    (name.into(), value)
}

fn main() {
    let samples: Map<String, Value> = (1..)
        .zip(SAMPLES)
        .map(|(id, sample)| describe(id, sample))
        .collect();
    println!("{:#}", Value::Object(samples));
}
