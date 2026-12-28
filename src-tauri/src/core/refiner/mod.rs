//! Cleans copied content for pasting. The stored original never changes.

pub mod color;
pub mod json;
pub mod text;
pub mod timestamp;
pub mod url;

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use similar::{Algorithm, ChangeTag, capture_diff_slices_deadline};

use crate::core::classifier;
use crate::dto::{ContentType, DiffKind, DiffSegment, RefineActionDto};

/// Larger texts would take long to compare and give thousands of pieces to draw.
const MAX_DIFF_BYTES: usize = 32 * 1024;
/// Past this time the comparison gets coarser, but stays correct.
const DIFF_TIME: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub content_type: ContentType,
    pub text: &'a str,
    pub has_html: bool,
}

/// Every action of a type with its label. The default comes first.
fn actions_for(source: Source) -> &'static [(&'static str, &'static str)] {
    const UNBREAK: (&str, &str) = ("text_unbreak", "줄 합치기");
    const PLAIN: (&str, &str) = ("text_plain", "서식 제거");
    const TRIM: (&str, &str) = ("text_trim_blank_lines", "빈 줄 줄이기");
    match source.content_type {
        ContentType::Url => &[
            ("url_clean", "추적 정보 제거"),
            ("url_markdown", "마크다운 링크"),
            ("url_decode", "주소를 읽기 쉽게"),
        ],
        ContentType::RichText if classifier::is_wrapped_prose(source.text) => {
            &[UNBREAK, PLAIN, TRIM]
        }
        ContentType::RichText => &[PLAIN, UNBREAK, TRIM],
        ContentType::CodeJson => &[
            ("json_pretty", "보기 좋게 정리"),
            ("json_minify", "한 줄로"),
            ("json_unescape", "이스케이프 풀기"),
        ],
        ContentType::Color => &[
            ("color_toggle_hex_rgb", "HEX/RGB 변환"),
            ("color_hsl", "HSL로"),
            ("color_hex_no_hash", "# 없는 HEX"),
        ],
        ContentType::Timestamp => &[("ts_local", "현지 시각"), ("ts_iso_utc", "ISO 8601 UTC")],
        ContentType::PlainText => &[
            ("text_clean_ws", "공백 정리"),
            UNBREAK,
            ("text_upper", "대문자로"),
            ("text_lower", "소문자로"),
            ("text_camel_snake", "camelCase/snake_case"),
            ("text_base64_decode", "Base64 풀기"),
        ],
        ContentType::Image => &[],
    }
}

/// Returns `None` when the action does not belong to the type, fails or changes nothing.
pub fn refine(source: Source, action_id: &str) -> Option<String> {
    let text = source.text;
    if !actions_for(source).iter().any(|(id, _)| *id == action_id) {
        return None;
    }
    let refined = match action_id {
        "url_clean" => url::clean(text),
        "url_markdown" => url::markdown(text)?,
        "url_decode" => url::decode(text)?,
        "text_unbreak" if text.trim().contains('\n') => text::unbreak(text),
        // Dropping the formatting is a change, even though the letters stay the same.
        "text_plain" => return source.has_html.then(|| text.to_owned()),
        "text_trim_blank_lines" => text::trim_blank_lines(text),
        "text_clean_ws" => text::clean_whitespace(text),
        "text_upper" => text.to_uppercase(),
        "text_lower" => text.to_lowercase(),
        "text_camel_snake" => text::camel_snake(text),
        "text_base64_decode" => text::base64_decode(text)?,
        "json_pretty" => json::pretty(text)?,
        "json_minify" => json::minify(text)?,
        // Without anything escaped it would only repeat the default action.
        "json_unescape" => {
            json::unescape(text).filter(|r| json::pretty(text).as_ref() != Some(r))?
        }
        "color_toggle_hex_rgb" => color::toggle(text)?,
        "color_hsl" => color::hsl(text)?,
        "color_hex_no_hash" => color::hex_no_hash(text)?,
        "ts_local" => timestamp::local(classifier::timestamp_ms(text.trim())?, &chrono::Local)?,
        "ts_iso_utc" => timestamp::iso_utc(classifier::timestamp_ms(text.trim())?)?,
        _ => return None,
    };
    let is_same = if source.content_type == ContentType::CodeJson {
        refined == text.trim().replace('\r', "")
    } else {
        refined == text
    };
    (!is_same).then_some(refined)
}

pub fn refine_default(source: Source) -> Option<String> {
    let (id, _) = actions_for(source).first()?;
    refine(source, id)
}

/// Lists only the actions that would change this text.
pub fn actions(source: Source) -> Vec<RefineActionDto> {
    actions_for(source)
        .iter()
        .enumerate()
        .filter(|(_, (id, _))| refine(source, id).is_some())
        .map(|(index, &(id, label))| RefineActionDto {
            id,
            label,
            is_default: index == 0,
        })
        .collect()
}

/// Compares word by word. Returns nothing for large texts.
pub fn diff(before: &str, after: &str) -> Vec<DiffSegment> {
    if before.len() + after.len() > MAX_DIFF_BYTES {
        return Vec::new();
    }
    let (old, new) = (words(before), words(after));
    let deadline = Some(Instant::now() + DIFF_TIME);
    let mut segments: Vec<DiffSegment> = Vec::new();
    for operation in capture_diff_slices_deadline(Algorithm::Myers, &old, &new, deadline) {
        for change in operation.iter_changes(&old, &new) {
            let kind = match change.tag() {
                ChangeTag::Equal => DiffKind::Equal,
                ChangeTag::Delete => DiffKind::Delete,
                ChangeTag::Insert => DiffKind::Insert,
            };
            match segments.last_mut() {
                Some(last) if last.kind == kind => last.text.push_str(change.value()),
                _ => segments.push(DiffSegment {
                    kind,
                    text: change.value().to_owned(),
                }),
            }
        }
    }
    segments
}

/// Words, stretches of whitespace and single symbols. Together they are the whole text.
fn words(text: &str) -> Vec<&str> {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\w+|\s+|[^\w\s]").expect("the pattern is a valid constant"));
    WORD.find_iter(text).map(|word| word.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::classifier::classify;

    fn source(text: &str, has_html: bool) -> Source<'_> {
        Source {
            content_type: classify(text, has_html).content_type,
            text,
            has_html,
        }
    }

    fn ids(source: Source) -> Vec<&'static str> {
        actions(source).iter().map(|action| action.id).collect()
    }

    fn segments(before: &str, after: &str) -> Vec<(DiffKind, String)> {
        diff(before, after)
            .into_iter()
            .map(|segment| (segment.kind, segment.text))
            .collect()
    }

    #[test]
    fn each_type_has_its_default() {
        let code = "fn main() {\n    println!(\"hi\");\n}";
        for (text, has_html, expected) in [
            (
                "https://a.com/?utm_source=x&id=1",
                false,
                Some("https://a.com/?id=1"),
            ),
            ("https://a.com/?id=1", false, None),
            (r#"{"a":1}"#, false, Some("{\n  \"a\": 1\n}")),
            ("{\r\n  \"a\": 1\r\n}\r\n", false, None),
            ("#1E90FF", false, Some("rgb(30, 144, 255)")),
            (" 글 ", false, Some("글")),
            ("글", false, None),
            (code, false, None),
            (code, true, Some(code)),
            ("웹에서\n복사한 글", true, Some("웹에서\n복사한 글")),
        ] {
            assert_eq!(
                refine_default(source(text, has_html)).as_deref(),
                expected,
                "{text}"
            );
        }
        let pdf = "클립보드 기록을 보관하는 도구는 많지만 붙여넣기 전에\r\n내용을 다듬어 주는 도구는 드물다. 이 문서는 복사한\r\n글을 정리하는 방법을 설명하고 보여 준다.";
        for has_html in [false, true] {
            assert_eq!(
                refine_default(source(pdf, has_html)).unwrap(),
                pdf.replace("\r\n", " ")
            );
        }
    }

    #[test]
    fn lists_only_actions_that_do_something() {
        assert_eq!(
            ids(source("https://a.com/%ED%95%9C", false)),
            ["url_markdown", "url_decode"]
        );
        assert_eq!(ids(source("hello", false)), ["text_upper"]);
        assert_eq!(ids(source("1735344000", false)), ["ts_local", "ts_iso_utc"]);
        assert_eq!(
            ids(source("웹에서\n복사한 글", true)),
            ["text_plain", "text_unbreak"]
        );
        let first = &actions(source("#1E90FF", false))[0];
        assert!(first.is_default && first.id == "color_toggle_hex_rgb");
        assert_eq!(refine(source("hello", false), "url_clean"), None);
        let image = Source {
            content_type: ContentType::Image,
            text: "",
            has_html: false,
        };
        assert!(actions(image).is_empty() && refine_default(image).is_none());
    }

    #[test]
    fn diff_shows_exactly_what_was_removed() {
        use DiffKind::*;
        assert!(
            segments(
                "https://example.com/a?utm_source=x&id=1",
                "https://example.com/a?id=1"
            ) == [
                (Equal, "https://example.com/a?".into()),
                (Delete, "utm_source=x&".into()),
                (Equal, "id=1".into()),
            ]
        );
        assert!(
            segments("잘린\r\n줄", "잘린 줄")
                == [
                    (Equal, "잘린".into()),
                    (Delete, "\r\n".into()),
                    (Insert, " ".into()),
                    (Equal, "줄".into()),
                ]
        );
    }

    #[test]
    fn diff_rebuilds_both_sides_and_skips_large_texts() {
        let (before, after) = ("가 나\n다 a_b-c", "나 다\n\n라 a_b c");
        let side = |skip| {
            segments(before, after)
                .into_iter()
                .filter(|s| s.0 != skip)
                .map(|s| s.1)
                .collect::<String>()
        };
        assert_eq!(side(DiffKind::Insert), before);
        assert_eq!(side(DiffKind::Delete), after);
        assert!(diff(&"가 ".repeat(10_000), "나").is_empty());
    }
}
