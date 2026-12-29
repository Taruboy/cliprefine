//! Finds secrets in copied text so that they are never shown by accident.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use aho_corasick::AhoCorasick;
use regex::Regex;

use crate::dto::ContentType;

const MASK: &str = "••••••••";
const PREVIEW_CHARS: usize = 200;
/// Shorter values appear by chance all over a text.
const MIN_REPEATED_CHARS: usize = 4;
/// Searching for many values at once is only fast while each of them is short.
const LONG_VALUE_BYTES: usize = 256;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is a valid constant")
}

/// Returns the byte ranges of secrets, sorted and without overlaps.
pub fn find(text: &str, content_type: ContentType) -> Vec<Range<usize>> {
    // `(?-u:\b)` also finds a token that directly follows a Korean letter.
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
            (?-u:\b) (?:
                gh[pousr]_[A-Za-z0-9]{36,}
                | github_pat_[A-Za-z0-9_]{22,}
                | (?:AKIA|ASIA)[0-9A-Z]{16}(?-u:\b)
                | sk-[A-Za-z0-9_-]{20,}
                | xox[abeoprs]-[A-Za-z0-9-]{10,}
                | AIza[0-9A-Za-z_-]{35}
                | eyJ[A-Za-z0-9_-]{5,}\.eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]+
            )
            | (?s:-----BEGIN\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----.*?
                (?:-----END\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----|\z))",
        )
    });
    // A name and its separator, up to where the value starts. Group 1 is a name whose value may have
    // several words, and group 2 the separator.
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"(?ix)
            (?: (password|passphrase|passwd|pwd|비밀번호|비번|암호)
              | token
              | secret(?:[_-]?(?:access[_-]?)?key)?
              | (?:api|access|private)[_-]?key )
            [\\"'\])]* \s* (?:\([^()\n]{0,20}\) \s*)?
            ([:=：]+ >? \s*)"#,
        )
    });
    // The value is in group 1, 2 or 3. A missing closing quote still ends at the line break.
    static VALUE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"(?x)^
            (?: \\?"((?:\\.|[^"\\\n])*) | \\?'((?:\\.|[^'\\\n])*) | ([^\s&"'][^\s]*) )"#,
        )
    });
    // What follows a name in typed code: `string = "value"`, `&'static str = "value"`.
    static TYPED_VALUE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r#"^(?:[^=\n"']|'\w+\s){1,60}=\s*(?:"((?:\\.|[^"\\\n])*)|'((?:\\.|[^'\\\n])*))"#)
    });
    static KOREAN_NOTE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?:비밀번호|비번|암호)[는은]?[ \t]+([!-~]{4,})"));
    // Up to the last `@`, because passwords may contain one.
    static USER_INFO: LazyLock<Regex> = LazyLock::new(|| pattern(r"://[^\s/:@]*:([^\s/]+)@"));

    let mut found: Vec<Range<usize>> = TOKEN.find_iter(text).map(|m| m.range()).collect();
    // How far the last value of each kind reaches: bare, in double and in single quotes.
    let (mut bare_end, mut double_end, mut single_end) = (0, 0, 0);
    for captures in NAME.captures_iter(text) {
        let (Some(name), Some(separator)) = (captures.get(0), captures.get(2)) else {
            continue;
        };
        // In commands and logs, `password=abc next` ends at the space.
        let has_words = captures.get(1).is_some()
            && (separator.as_str().contains([':', '：'])
                || separator.as_str().ends_with(char::is_whitespace));
        let rest = &text[name.end()..];
        // A value of the same kind inside another ends where that one ends. Reading it again
        // would take minutes for a long line with thousands of names.
        let is_hidden = if rest.starts_with(r#"\""#) {
            name.end() < double_end
        } else if rest.starts_with(r"\'") {
            name.end() < single_end
        } else {
            name.end() < bare_end && !rest.starts_with(['"', '\''])
        };
        let mut add = |start: usize, length: usize| {
            found.push(name.end() + start..name.end() + start + length);
        };
        if !is_hidden && let Some(captures) = VALUE.captures(rest) {
            if let Some(value) = captures.get(1).or(captures.get(2)) {
                add(value.start(), value.len());
                let end = if captures.get(1).is_some() {
                    &mut double_end
                } else {
                    &mut single_end
                };
                *end = name.end() + value.end();
            } else if let Some(value) = captures.get(3) {
                let length = query_value_len(value.as_str());
                add(value.start(), length);
                bare_end = name.end() + value.start() + length;
                if has_words && length == value.len() {
                    let more = more_words(value.as_str(), &rest[value.end()..]);
                    add(value.end() + more.start, more.len());
                    bare_end += more.end;
                }
            }
        }
        if let Some(captures) = TYPED_VALUE.captures(rest)
            && let Some(value) = captures.get(1).or(captures.get(2))
        {
            add(value.start(), value.len());
        }
    }
    for value in KOREAN_NOTE.captures_iter(text).filter_map(|c| c.get(1)) {
        if value.as_str().bytes().any(|b| b.is_ascii_digit()) {
            let more = more_words(value.as_str(), &text[value.end()..]);
            found.push(value.range());
            found.push(value.end() + more.start..value.end() + more.end);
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

/// Finds the secrets of `raw` in a text made from it, also where they lost their name.
/// Whitespace is ignored, because refining may break or join lines inside a secret.
pub fn find_in_refined(
    refined: &str,
    content_type: ContentType,
    raw: &str,
    secrets: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut found = find(refined, content_type);
    let (long, short): (HashSet<String>, HashSet<String>) = secrets
        .iter()
        .map(|secret| compact(&raw[secret.clone()]).0)
        .filter(|value| value.chars().count() >= MIN_REPEATED_CHARS)
        .partition(|value| value.len() > LONG_VALUE_BYTES);
    // Hiding everything is the safe answer in the unlikely case that the search cannot be built.
    let Ok(search) = AhoCorasick::new(short) else {
        found.push(0..refined.len());
        return merge(found);
    };
    let (text, positions) = compact(refined);
    let long = long.iter().flat_map(|value| {
        text.match_indices(value.as_str())
            .map(|(at, value)| at..at + value.len())
    });
    let short = search.find_overlapping_iter(&text).map(|m| m.range());
    found.extend(
        long.chain(short)
            .map(|r| positions[r.start]..positions[r.end - 1] + 1),
    );
    merge(found)
}

/// The text without whitespace, and where each of its bytes was.
fn compact(text: &str) -> (String, Vec<usize>) {
    let mut compacted = String::with_capacity(text.len());
    let mut positions = Vec::with_capacity(text.len());
    for (at, letter) in text.char_indices().filter(|(_, c)| !c.is_whitespace()) {
        compacted.push(letter);
        positions.extend(at..at + letter.len_utf8());
    }
    (compacted, positions)
}

/// Stops at an `&` only when another query parameter follows, since passwords may contain one.
fn query_value_len(value: &str) -> usize {
    static NEXT_PARAMETER: LazyLock<Regex> = LazyLock::new(|| pattern(r"&[\w.%\[\]-]+="));
    NEXT_PARAMETER
        .find(value)
        .map_or(value.len(), |m| m.start())
}

/// Where the other words of a password are in `rest`, which follows its `first` word. They are kept
/// apart from the first one, which is then also found where it appears alone.
fn more_words(first: &str, rest: &str) -> Range<usize> {
    let (mut word, mut end) = (first, 0);
    while !word.ends_with([',', ';', ')', ']', '}'])
        && let Some(after) = rest[end..].strip_prefix([' ', '\u{a0}'])
    {
        let next = after.split(char::is_whitespace).next().unwrap_or_default();
        let is_something_else = next.is_empty()
            || next == "-"
            || next.starts_with(['(', '[', '{', '<', '#', '|', '/'])
            // Another name with its value, or an address.
            || next.contains([':', '：', '='])
            // A Korean remark about the password.
            || (first.is_ascii() && !next.is_ascii());
        if is_something_else {
            break;
        }
        end = rest.len() - after.len() + next.len();
        word = next;
    }
    let start = rest[..end].chars().next().map_or(0, char::len_utf8);
    start..end
}

fn looks_like_password(word: &str) -> bool {
    static EVERYDAY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
            ^[^@]+@[^@]+\.[A-Za-z]{2,}$                   # email
            | \.[A-Za-z][A-Za-z0-9]{0,4}$                 # file name
            | ^[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$
            | ^[A-Z]+(?:-\d+)+$                           # ticket or invoice
            | ^v?\d+(?:\.\d+)+                            # version
            | ^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}[\d:.]*(?:Z|[+-]\d{2}:?\d{2})?$
            | ^\w+(?:::\w+)+$                             # code path
            | ^[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*\(.*\);?$
            | ^[A-Za-z][A-Za-z0-9+.-]*://                 # address
            | ^(?:Ctrl|Alt|Shift|Win)\+",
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
        && !is_path(word)
}

/// Random keys often contain a slash, so a slash alone does not make a path.
fn is_path(word: &str) -> bool {
    static ROOTED: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^(?:[A-Za-z]:[/\\]|\\\\|\.{0,2}/|~/)"));
    static KEY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9+/]{32,}={0,2}$"));
    // Letters, then digits, then an extension. Random text mixes them.
    static SEGMENT: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^[A-Za-z_.-]*[\d._-]*(?:\.[A-Za-z][A-Za-z0-9]{0,4})?$"));
    word.contains(['/', '\\'])
        && (ROOTED.is_match(word) && !KEY.is_match(word)
            || word.split(['/', '\\']).all(|part| SEGMENT.is_match(part)))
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

    #[test]
    fn code_and_notes_never_show_the_named_secret() {
        for text in [
            "'password' => 'hunter2',",
            r#"const password: string = "hunter2";"#,
            r#"password: str = "hunter2""#,
            r#"let api_key: &str = "hunter2";"#,
            r#"const TOKEN: &'static str = "hunter2";"#,
            "$config['password'] = 'hunter2';",
            r#"password := "hunter2""#,
            "postgres://admin:P@hunter2@db/app",
            "postgres://admin:hunter2@ss@db/app",
            "비밀번호：hunter2",
            "비밀번호(필수): hunter2",
            "비밀번호 hunter2",
            "비번은 hunter2 입니다",
        ] {
            assert!(
                !masked(text).contains("hunter2"),
                "{text} -> {}",
                masked(text)
            );
        }
        assert_eq!(
            masked("postgres://a:P@ss@db/app"),
            "postgres://a:••••••••@db/app"
        );
        assert_eq!(masked("비밀번호 변경 안내"), "비밀번호 변경 안내");
    }

    #[test]
    fn masks_every_word_of_a_password() {
        let two = "•••••••• ••••••••";
        for (text, expected) in [
            (
                "password: correct horse battery staple",
                format!("password: {two}"),
            ),
            ("Password = correct horse", format!("Password = {two}")),
            ("passphrase: correct horse", format!("passphrase: {two}")),
            (
                "비밀번호: correct & horse 입니다",
                format!("비밀번호: {two} 입니다"),
            ),
            (
                "비밀번호: 파란 하늘 고래\n끝",
                format!("비밀번호: {two}\n끝"),
            ),
            (
                "비번은 hunter2 horse 입니다",
                format!("비번은 {two} 입니다"),
            ),
            ("pwd: blue whale id: bob", format!("pwd: {two} id: bob")),
            ("pwd: blue whale (집)", format!("pwd: {two} (집)")),
            ("pwd: blue whale # wifi", format!("pwd: {two} # wifi")),
            (
                "db:\n  password: blue whale\n  port: 1",
                format!("db:\n  password: {two}\n  port: 1"),
            ),
        ] {
            assert_eq!(masked(text), expected);
        }
        // The first word is hidden wherever it appears, even when the others were not part of it.
        let raw = "password: hunter2 temporary\nhunter2";
        let found = find_in_refined(
            raw,
            ContentType::PlainText,
            raw,
            &find(raw, ContentType::PlainText),
        );
        assert!(!mask(raw, &found).contains("hunter2"));
    }

    #[test]
    fn what_follows_a_password_stays_readable() {
        for (text, expected) in [
            (
                "mysql --password=hunter2 shop",
                "mysql --password=•••••••• shop",
            ),
            (
                "password: hunter2 https://a.com/b",
                "password: •••••••• https://a.com/b",
            ),
            (
                "password: hunter2, expires Friday",
                "password: •••••••• expires Friday",
            ),
            ("password: hunter2\tbob", "password: ••••••••\tbob"),
            ("password: hunter2 user=bob", "password: •••••••• user=bob"),
            (
                "비밀번호: 1234 로 바꿨어요",
                "비밀번호: •••••••• 로 바꿨어요",
            ),
            ("token: abc for bob", "token: •••••••• for bob"),
        ] {
            assert_eq!(masked(text), expected);
        }
    }

    #[test]
    fn masks_tokens_that_follow_korean_letters() {
        let token = format!("ghp_{}", "aB3".repeat(12));
        assert_eq!(masked(&format!("토큰{token}")), "토큰••••••••");
    }

    #[test]
    fn slashes_do_not_hide_keys_from_masking() {
        for key in [
            "wJa9rXUtnFEMI/K7MDENG/bPx4RfiCYEXAMPLEKEY",
            "3q2+7wAAx9Zk/1Lm0PqRs8TuVwXyZa4bCdEfGhIjKl0=",
            "/q2+7wAAx9Zk/1Lm0PqRs8TuVwXyZa4bCdEfGhIjKl0=",
            "P@ss/w0rd1",
        ] {
            assert_eq!(masked(key), "••••••••", "{key}");
        }
        for path in [
            "/Users/Me/Projects/App2/src/components",
            "src/components/Button2/MainPage",
            "/usr/lib/x86_64-linux-gnu/Qt5",
            r"\\Server1\Share",
            "~/Work/v2Api",
            "github.com/User/repo2/issues/12",
            "2026-12-28/Report1",
        ] {
            assert_eq!(masked(path), path);
        }
    }

    #[test]
    fn leaves_code_dates_and_shortcuts_alone() {
        for text in [
            "2026-12-28T10:00:00Z",
            "2026-12-28T10:00:00.123+09:00",
            "ContentType::PlainText2",
            "std::HashMap",
            "setItems(found)",
            "document.getElementById('a')",
            "INV-2026-0012",
            "Ctrl+Shift+4",
        ] {
            assert_eq!(masked(text), text);
        }
    }

    #[test]
    fn a_secret_is_hidden_even_when_refining_removes_its_name() {
        let raw = "password=hunter2";
        let found = find_in_refined(
            "값: hunter2 끝",
            ContentType::PlainText,
            raw,
            &find(raw, ContentType::PlainText),
        );
        assert_eq!(mask("값: hunter2 끝", &found), "값: •••••••• 끝");
    }

    #[test]
    fn many_names_on_one_line_are_found_quickly() {
        let start = std::time::Instant::now();
        for line in [
            r#""token":null,"#.repeat(20_000),
            r#"\"token\":\"abc\","#.repeat(20_000),
            r#"\\\"token\\\":\\\"abc\\\","#.repeat(20_000),
            r"\'token\':\'abc\',".repeat(20_000),
        ] {
            assert_eq!(find(&line, ContentType::PlainText).len(), 1);
        }
        assert!(start.elapsed().as_secs() < 5);
        // A value that starts inside a hidden one may still reach further.
        assert_eq!(
            masked(r#"password=abc;secret="my pass word" end"#),
            r#"password=••••••••" end"#
        );
    }

    #[test]
    fn one_long_repetitive_secret_is_hidden_quickly() {
        let start = std::time::Instant::now();
        let raw = r#"\"password: "#.repeat(10_000);
        let secrets = find(&raw, ContentType::PlainText);
        let refined = raw.replace(' ', "\n");
        let hidden = find_in_refined(&refined, ContentType::PlainText, &raw, &secrets);
        assert!(!mask(&refined, &hidden).contains("password"));
        assert!(start.elapsed().as_secs() < 5);
    }
}
