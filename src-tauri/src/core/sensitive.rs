//! Finds secrets in copied text so that they are never shown by accident.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::dto::ContentType;

const MASK: &str = "••••••••";
const PREVIEW_CHARS: usize = 200;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is a valid constant")
}

/// Returns the byte ranges of secrets, sorted and without overlaps.
pub fn find(text: &str, content_type: ContentType) -> Vec<Range<usize>> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
            \bgh[pousr]_[A-Za-z0-9]{36,}
            | \bgithub_pat_[A-Za-z0-9_]{22,}
            | \b(?:AKIA|ASIA)[0-9A-Z]{16}\b
            | \bsk-[A-Za-z0-9_-]{20,}
            | \bxox[abeoprs]-[A-Za-z0-9-]{10,}
            | \bAIza[0-9A-Za-z_-]{35}
            | \beyJ[A-Za-z0-9_-]{5,}\.eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]+
            | (?s:-----BEGIN\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----.*?
                (?:-----END\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----|\z))",
        )
    });
    // The value is in group 1, 2 or 3. A missing closing quote still ends at the line break.
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"(?ix)
            (?: (?:password|passwd|pwd|token)
              | secret(?:[_-]?(?:access[_-]?)?key)?
              | (?:api|access|private)[_-]?key
              | 비밀번호 | 비번 | 암호 )
            [\\"']* \s* [:=]+ \s*
            (?: \\?"((?:\\.|[^"\\\n])*) | \\?'((?:\\.|[^'\\\n])*) | ([^\s&"'][^\s]*) )"#,
        )
    });
    static USER_INFO: LazyLock<Regex> = LazyLock::new(|| pattern(r"://[^\s/:@]*:([^\s/@]+)@"));

    let mut found: Vec<Range<usize>> = TOKEN.find_iter(text).map(|m| m.range()).collect();
    for captures in NAMED.captures_iter(text) {
        if let Some(value) = captures.get(1).or(captures.get(2)) {
            found.push(value.range());
        } else if let Some(value) = captures.get(3) {
            found.push(value.start()..value.start() + query_value_len(value.as_str()));
        }
    }
    found.extend(
        USER_INFO
            .captures_iter(text)
            .filter_map(|c| c.get(1).map(|m| m.range())),
    );
    // A value found above is enough: "password=…" should keep its readable name.
    if found.is_empty() && matches!(content_type, ContentType::PlainText | ContentType::RichText) {
        let word = text.trim();
        if looks_like_password(word) {
            let start = text.len() - text.trim_start().len();
            found.push(start..start + word.len());
        }
    }
    merge(found)
}

/// Stops at an `&` only when another query parameter follows, since passwords may contain one.
fn query_value_len(value: &str) -> usize {
    static NEXT_PARAMETER: LazyLock<Regex> = LazyLock::new(|| pattern(r"&[\w.%\[\]-]+="));
    NEXT_PARAMETER
        .find(value)
        .map_or(value.len(), |m| m.start())
}

fn looks_like_password(word: &str) -> bool {
    static EVERYDAY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
            [/\\]                                         # path
            | ^[^@]+@[^@]+\.[A-Za-z]{2,}$                 # email
            | \.[A-Za-z][A-Za-z0-9]{0,4}$                 # file name
            | ^[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$
            | ^[A-Z]+-\d+$                                # ticket
            | ^v?\d+(?:\.\d+)+                            # version",
        )
    });
    let has = |test: fn(&u8) -> bool| usize::from(word.bytes().any(|b| test(&b)));
    let kinds = has(u8::is_ascii_lowercase)
        + has(u8::is_ascii_uppercase)
        + has(u8::is_ascii_digit)
        + has(u8::is_ascii_punctuation);
    (8..=64).contains(&word.len())
        && word.bytes().all(|b| b.is_ascii_graphic())
        && kinds >= 3
        && !EVERYDAY.is_match(word)
}

fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|range| !range.is_empty());
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

pub fn mask(text: &str, secrets: &[Range<usize>]) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut position = 0;
    for secret in secrets {
        masked.push_str(&text[position..secret.start]);
        masked.push_str(MASK);
        position = secret.end;
    }
    masked.push_str(&text[position..]);
    masked
}

/// One line for the history list. Masking comes first, so cutting cannot expose part of a secret.
pub fn preview(text: &str, secrets: &[Range<usize>]) -> String {
    mask(text, secrets)
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .take(PREVIEW_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(text: &str) -> String {
        mask(text, &find(text, ContentType::PlainText))
    }

    #[test]
    fn masks_known_tokens_inside_text() {
        let a = |n| "aB3".repeat(20)[..n].to_string();
        for token in [
            format!("ghp_{}", a(36)),
            format!("github_pat_{}", a(30)),
            format!("AKIA{}", "A1".repeat(8)),
            format!("sk-{}", a(40)),
            format!("sk-ant-api03-{}", a(40)),
            format!("xoxb-{}", a(24)),
            format!("AIza{}", a(35)),
            format!("eyJ{0}.eyJ{0}.{0}", a(20)),
            format!(
                "-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----",
                a(40)
            ),
            format!("-----BEGIN PRIVATE KEY-----\n{}", a(40)),
        ] {
            assert_eq!(masked(&format!("앞 {token}")), "앞 ••••••••", "{token}");
        }
    }

    #[test]
    fn masks_only_the_named_value() {
        for (text, expected) in [
            ("password=hunter2 next", "password=•••••••• next"),
            (
                "https://a.com/?token=abc&page=2",
                "https://a.com/?token=••••••••&page=2",
            ),
            (
                r#"{"api_key": "abc 123", "n": 1}"#,
                r#"{"api_key": "••••••••", "n": 1}"#,
            ),
            ("DB_SECRET: 'x y'", "DB_SECRET: '••••••••'"),
            ("비밀번호: 1234", "비밀번호: ••••••••"),
            ("비번 = abcd", "비번 = ••••••••"),
            (
                "postgres://user:p4ss@host/db",
                "postgres://user:••••••••@host/db",
            ),
        ] {
            assert_eq!(masked(text), expected);
        }
    }

    #[test]
    fn masks_password_like_words_in_plain_and_rich_text_only() {
        for word in [
            "Tr0ub4dor&3",
            "correct-Horse7",
            "aB3aB3aB3",
            "  P@ssw0rd!  ",
        ] {
            assert_eq!(masked(word).trim(), "••••••••", "{word}");
            assert_eq!(find(word, ContentType::RichText).len(), 1);
            assert!(find(word, ContentType::Url).is_empty());
        }
    }

    #[test]
    fn leaves_everyday_text_alone() {
        for text in [
            "그냥 평범한 문장입니다.",
            "토큰을 새로 발급받으세요",
            "Meeting at 3PM!",
            "Ab1!",
            "password",
            "2026-12-28",
            "Kim.Minsu99@example.com",
            r"C:\Users\Me\File1",
            "/usr/Local/bin2",
            "Report_2026.PDF",
            "src/Main2.rs",
            "550e8400-e29b-41d4-a716-446655440000",
            "PROJ-1234",
            "v1.2.3-beta",
            "https://example.com/?page=2",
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
}
