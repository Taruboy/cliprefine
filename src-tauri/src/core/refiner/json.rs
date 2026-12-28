//! Formats JSON without going through parsed values, which would reorder keys, drop repeated
//! ones and round large numbers.

use serde::de::IgnoredAny;

/// Indenting deeply nested data can multiply its size.
const MAX_BYTES: usize = 10 * 1024 * 1024;
/// The depth that serde_json reads, so that a result can always be read again.
const MAX_DEPTH: usize = 128;

/// Like the other functions here, returns `None` for invalid JSON and for huge results.
pub fn pretty(text: &str) -> Option<String> {
    format(text, true, false)
}

pub fn minify(text: &str) -> Option<String> {
    format(text, false, false)
}

/// Shows escaped letters as they are and opens JSON that is stored inside a string.
pub fn unescape(text: &str) -> Option<String> {
    format(text, true, true)
}

fn format(text: &str, pretty: bool, unescape: bool) -> Option<String> {
    let mut writer = Writer {
        out: String::with_capacity(text.len()),
        depth: 0,
        pretty,
        unescape,
    };
    (is_valid(text) && writer.write(text)).then_some(writer.out)
}

fn is_valid(text: &str) -> bool {
    serde_json::from_str::<IgnoredAny>(text).is_ok()
}

struct Writer {
    out: String,
    depth: usize,
    pretty: bool,
    unescape: bool,
}

impl Writer {
    /// Writes valid JSON. Returns false when the result gets too large or too deep.
    fn write(&mut self, json: &str) -> bool {
        let mut rest = json.trim_start();
        while let Some(first) = rest.chars().next() {
            let length = match first {
                '"' => string_len(rest),
                '{' | '}' | '[' | ']' | ',' | ':' => 1,
                _ => rest
                    .find(|c: char| c.is_whitespace() || ",]}".contains(c))
                    .unwrap_or(rest.len()),
            };
            let (token, after) = rest.split_at(length);
            rest = after.trim_start();
            match first {
                '{' | '[' if rest.starts_with(['}', ']']) => {
                    self.out.push_str(token);
                    self.out.push_str(&rest[..1]);
                    rest = rest[1..].trim_start();
                }
                '{' | '[' => {
                    self.out.push_str(token);
                    self.depth += 1;
                    self.new_line();
                }
                '}' | ']' => {
                    self.depth -= 1;
                    self.new_line();
                    self.out.push_str(token);
                }
                ',' => {
                    self.out.push_str(token);
                    self.new_line();
                }
                ':' => self.out.push_str(if self.pretty { ": " } else { ":" }),
                '"' if self.unescape => self.write_unescaped(token, rest.starts_with(':')),
                _ => self.out.push_str(token),
            }
            if self.out.len() > MAX_BYTES || self.depth > MAX_DEPTH {
                return false;
            }
        }
        true
    }

    fn new_line(&mut self) {
        if self.pretty {
            self.out.push('\n');
            self.out.extend(std::iter::repeat_n("  ", self.depth));
        }
    }

    fn write_unescaped(&mut self, token: &str, is_key: bool) {
        // Half of a surrogate pair is no letter, so such a string stays escaped.
        let Ok(value) = serde_json::from_str::<String>(token) else {
            return self.out.push_str(token);
        };
        if !is_key && value.trim_start().starts_with(['{', '[']) && is_valid(&value) {
            let (length, depth) = (self.out.len(), self.depth);
            if self.write(&value) {
                return;
            }
            self.out.truncate(length);
            self.depth = depth;
        }
        match serde_json::to_string(&value) {
            Ok(string) => self.out.push_str(&string),
            Err(_) => self.out.push_str(token),
        }
    }
}

/// The length of the string that starts the text, with its quotes.
fn string_len(text: &str) -> usize {
    let mut escaped = true; // Skips the opening quote.
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_changes_nothing_but_whitespace() {
        let text = r#" {"b":1,"a":12345678901234567890123,"a":2.10,"s":"\u00e9 \" { , :","e":{},"l":[ ],"n":[1,[true]]} "#;
        let expected = r#"{
  "b": 1,
  "a": 12345678901234567890123,
  "a": 2.10,
  "s": "\u00e9 \" { , :",
  "e": {},
  "l": [],
  "n": [
    1,
    [
      true
    ]
  ]
}"#;
        assert_eq!(pretty(text).as_deref(), Some(expected));
        let small = r#"{"b":1,"a":12345678901234567890123,"a":2.10,"s":"\u00e9 \" { , :","e":{},"l":[],"n":[1,[true]]}"#;
        assert_eq!(minify(expected).as_deref(), Some(small));
        assert_eq!(pretty("{a:1}"), None);
    }

    #[test]
    fn pretty_matches_the_usual_format() {
        let text = r#"{"a":[1,{"b":null}],"c":"x"}"#;
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(pretty(text), serde_json::to_string_pretty(&value).ok());
    }

    #[test]
    fn unescape_reveals_nested_json_and_letters() {
        let text = r#"{"p":"{\"a\":[1.0]}","k":"\uc548\ub155","q":"a\"b\n","{\"x\":1}":"[공지]","bad":"\ud800"}"#;
        let expected = r#"{
  "p": {
    "a": [
      1.0
    ]
  },
  "k": "안녕",
  "q": "a\"b\n",
  "{\"x\":1}": "[공지]",
  "bad": "\ud800"
}"#;
        assert_eq!(unescape(text).as_deref(), Some(expected));
    }

    #[test]
    fn huge_results_are_refused_quickly() {
        let row = format!(
            "{}{}{}",
            "[".repeat(120),
            vec!["1"; 1000].join(","),
            "]".repeat(120)
        );
        let text = format!("[{}]", vec![row; 400].join(","));
        let start = std::time::Instant::now();
        assert_eq!(pretty(&text), None);
        assert!(start.elapsed().as_secs() < 5);
        assert!(minify(&text).is_some());
    }
}
