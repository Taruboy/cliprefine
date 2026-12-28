//! Refines prose, code and identifiers.

use std::sync::LazyLock;

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use regex::{Captures, Regex};

use crate::core::classifier::{has_layout, has_line_structure};

/// Joins the lines of each paragraph. Blank lines between paragraphs stay as they are.
pub fn unbreak(text: &str) -> String {
    let mut joined = String::with_capacity(text.len());
    // Everything between the last line with content and the current one.
    let mut gap = String::new();
    let mut blank_seen = false;
    for line in text.split_inclusive('\n') {
        let content = line.trim();
        if content.is_empty() {
            gap.push_str(line);
            blank_seen = true;
            continue;
        }
        if !joined.is_empty() {
            if blank_seen {
                joined.push_str(&gap);
            } else if !(ends_in_hyphenated_word(&joined)
                && content.starts_with(|c: char| c.is_alphabetic()))
            {
                joined.push(' ');
            }
        }
        joined.push_str(content);
        gap.clear();
        gap.push_str(line_ending(line));
        blank_seen = false;
    }
    joined
}

fn ends_in_hyphenated_word(text: &str) -> bool {
    text.strip_suffix('-')
        .is_some_and(|word| word.ends_with(|c: char| c.is_alphabetic()))
}

fn line_ending(line: &str) -> &str {
    let content = line.strip_suffix('\n').unwrap_or(line);
    &line[content.strip_suffix('\r').unwrap_or(content).len()..]
}

/// Trims both ends and shortens long gaps. Lines that belong together keep their indentation,
/// and code and tables also keep their blank lines and empty last cells.
pub fn clean_whitespace(text: &str) -> String {
    let content = text.trim();
    if !content.contains('\n') || !has_line_structure(text) {
        return trim_blank_lines(content);
    }
    let start = text.len() - text.trim_start().len();
    let first_line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    if !has_layout(text) {
        return trim_blank_lines(text[first_line..].trim_end());
    }
    let end = text.trim_end().len();
    let last_line = text[end..]
        .find(['\r', '\n'])
        .map_or(text.len(), |at| end + at);
    text[first_line..last_line].trim_end_matches(' ').to_owned()
}

/// Leaves at most one blank line in a row.
pub fn trim_blank_lines(text: &str) -> String {
    let mut trimmed = String::with_capacity(text.len());
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let is_blank = |line: &&str| line.trim().is_empty();
        if is_blank(&line) && lines.next_if(is_blank).is_some() {
            while lines.next_if(is_blank).is_some() {}
            trimmed.push_str(line_ending(line));
        } else {
            trimmed.push_str(line);
        }
    }
    trimmed
}

/// Turns snake_case names into camelCase, or camelCase into snake_case when there are none.
pub fn camel_snake(text: &str) -> String {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[A-Za-z0-9_]+").expect("the pattern is a valid constant"));
    let is_snake = |name: &str| name.trim_matches('_').contains('_');
    let to_camel = NAME.find_iter(text).any(|name| is_snake(name.as_str()));
    NAME.replace_all(text, |name: &Captures| {
        let name = &name[0];
        if !to_camel {
            snake(name)
        } else if is_snake(name) {
            camel(name)
        } else {
            name.to_owned()
        }
    })
    .into_owned()
}

fn camel(name: &str) -> String {
    let core = name.trim_matches('_');
    let lead = name.len() - name.trim_start_matches('_').len();
    let is_constant = !core.contains(|c: char| c.is_ascii_lowercase());
    let mut result = name[..lead].to_owned();
    for (index, word) in core.split('_').filter(|word| !word.is_empty()).enumerate() {
        let mut word = word.to_owned();
        if is_constant {
            word.make_ascii_lowercase();
        }
        if index > 0 {
            word[..1].make_ascii_uppercase();
        }
        result.push_str(&word);
    }
    result + &name[lead + core.len()..]
}

/// A single capitalized word is left alone, since it is more likely prose than a name.
fn snake(name: &str) -> String {
    let bytes = name.as_bytes();
    let starts_word = |at: usize| {
        at > 0
            && bytes[at].is_ascii_uppercase()
            && (bytes[at - 1].is_ascii_lowercase()
                || bytes[at - 1].is_ascii_digit()
                || bytes[at - 1].is_ascii_uppercase()
                    && bytes.get(at + 1).is_some_and(u8::is_ascii_lowercase))
    };
    if !(0..bytes.len()).any(starts_word) {
        return name.to_owned();
    }
    let mut result = String::with_capacity(name.len() + 4);
    for (at, letter) in name.char_indices() {
        if starts_word(at) {
            result.push('_');
        }
        result.push(letter.to_ascii_lowercase());
    }
    result
}

/// Accepts the standard and the URL alphabet, with or without padding.
pub fn base64_decode(text: &str) -> Option<String> {
    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let encoded: String = text
        .split_whitespace()
        .collect::<String>()
        .replace('-', "+")
        .replace('_', "/");
    let decoded = String::from_utf8(ENGINE.decode(encoded).ok()?).ok()?;
    let is_text = !decoded.is_empty()
        && !decoded.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r'));
    is_text.then_some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_lines_but_keeps_paragraphs() {
        for (before, after) in [
            (
                "글이 잘린\r\n줄입니다.\r\n\r\n다음 문단",
                "글이 잘린 줄입니다.\r\n\r\n다음 문단",
            ),
            ("가 \n  나\n", "가 나"),
            (
                "an exam-\nple of a well-\nknown word",
                "an exam-ple of a well-known word",
            ),
            ("3 -\n4", "3 - 4"),
            ("가\n \n\n나", "가\n \n\n나"),
        ] {
            assert_eq!(unbreak(before), after);
        }
    }

    #[test]
    fn cleans_whitespace_without_breaking_code() {
        for (before, after) in [
            ("  안녕  ", "안녕"),
            ("\n\n글\n\n\n\n다음  \n", "글\n\n다음"),
            ("가\r\n \r\n\t\r\n\r\n나", "가\r\n\r\n나"),
            (
                "\n    if x {\n        y();\n    }\n",
                "    if x {\n        y();\n    }",
            ),
            ("가\n\n나", "가\n\n나"),
            (
                "def a():\n    return 1\n\n\ndef b():\n    return 2\n",
                "def a():\n    return 1\n\n\ndef b():\n    return 2",
            ),
            ("a\tb\tc\n1\t\t\n2\t3\t\r\n", "a\tb\tc\n1\t\t\n2\t3\t"),
        ] {
            assert_eq!(clean_whitespace(before), after);
        }
        assert_eq!(trim_blank_lines(" 가\n\n\n\n나 "), " 가\n\n나 ");
    }

    #[test]
    fn switches_between_camel_and_snake() {
        for (before, after) in [
            ("userName", "user_name"),
            ("UserName", "user_name"),
            ("HTTPServer", "http_server"),
            ("_privateName2", "_private_name2"),
            ("getUserId(userName)", "get_user_id(user_name)"),
            ("user_name", "userName"),
            ("MAX_ITEMS", "maxItems"),
            ("_private_name", "_privateName"),
            ("__init__", "__init__"),
            ("한글 문장", "한글 문장"),
        ] {
            assert_eq!(camel_snake(before), after);
        }
    }

    #[test]
    fn decodes_only_base64_that_holds_text() {
        assert_eq!(base64_decode("7JWI64WV").as_deref(), Some("안녕"));
        assert_eq!(base64_decode(" aGk_\n").as_deref(), Some("hi?"));
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some("hello"));
        assert_eq!(base64_decode("aGVsbG8").as_deref(), Some("hello"));
        for text in ["", "test", "그냥 글", "AAEC"] {
            assert_eq!(base64_decode(text), None, "{text}");
        }
    }
}
