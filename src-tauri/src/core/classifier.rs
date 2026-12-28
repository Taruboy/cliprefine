//! Decides what kind of content copied text is.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;
use url::Url;

use crate::core::refiner::color;
use crate::dto::ContentType;

/// 2000-01-01 up to, but not including, 2100-01-01, in seconds.
const TIMESTAMP_RANGE: std::ops::Range<i64> = 946_684_800..4_102_444_800;
/// Shorter lines are more likely a list of words than a paragraph cut by a PDF.
const MIN_WRAPPED_LINE: usize = 20;

pub struct Classified {
    pub content_type: ContentType,
    pub metadata_json: String,
}

pub fn classify(text: &str, has_html: bool) -> Classified {
    let trimmed = text.trim();
    let (content_type, metadata) = if color::parse(trimmed).is_some() {
        (ContentType::Color, json!({}))
    } else if let Some(epoch_ms) = timestamp_ms(trimmed) {
        (ContentType::Timestamp, json!({ "epoch_ms": epoch_ms }))
    } else if let Some(host) = web_host(trimmed) {
        (ContentType::Url, json!({ "host": host }))
    } else if is_json(trimmed) {
        (ContentType::CodeJson, json!({}))
    } else if has_html || is_wrapped_prose(text) {
        (ContentType::RichText, json!({}))
    } else {
        (ContentType::PlainText, json!({}))
    };
    Classified {
        content_type,
        metadata_json: metadata.to_string(),
    }
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is a valid constant")
}

/// Reads seconds or milliseconds since 1970, for dates from 2000 to 2099.
pub fn timestamp_ms(text: &str) -> Option<i64> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: i64 = text.parse().ok()?;
    let epoch_ms = match text.len() {
        10 => value * 1000,
        13 => value,
        _ => return None,
    };
    TIMESTAMP_RANGE
        .contains(&epoch_ms.div_euclid(1000))
        .then_some(epoch_ms)
}

fn web_host(text: &str) -> Option<String> {
    // Url::parse accepts spaces, so a sentence that starts with a link would pass.
    if text.contains(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    matches!(url.scheme(), "http" | "https")
        .then(|| url.host_str().map(str::to_owned))
        .flatten()
}

fn is_json(text: &str) -> bool {
    text.starts_with(['{', '[']) && serde_json::from_str::<serde_json::Value>(text).is_ok()
}

/// Code and tables, where even spaces and blank lines matter.
pub fn has_layout(text: &str) -> bool {
    content_lines(text).any(|line| {
        line.contains('\t') || line.starts_with("  ") || line.trim_end().ends_with(['{', '}', ';'])
    })
}

/// Lines that mean something on their own, such as code, tables, lists, chats and logs.
pub fn has_line_structure(text: &str) -> bool {
    static MARKED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
            ^\s*(?:[-*•]|\d+[.)]|[A-Za-z][.)])\s      # list item
            | ^\s*[·○●◦▪▫■□▶►※☐☑✓✔①-⑳㉠-㉻]
            | ^\s*[\#<>|\[$+@/\\~%&=]                  # markup, tag, prompt or diff
            | \s--?[A-Za-z]                            # command option
            | [A-Za-z_]\w*\((?:.*[\x22'].*)?\)\s*:?$   # call with no or quoted arguments",
        )
    });
    // One such line may be chance in a paragraph, so these count only from the second one on.
    static REPEATED: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            r"^\s*\d{4}[-./]\d{1,2}[-./]\d{1,2}(?:\D|$)|^\s*\d{1,2}:\d{2}|\d:\d{2}:\d{2}",
            r"^\s*(?:SELECT|FROM|WHERE|AND|ORDER BY|GROUP BY|INSERT|UPDATE|DELETE|JOIN|VALUES|SET)\b",
            r"^\s*[가-힣][.)]\s",
            // A label or an assignment.
            r"^\s*[^\s:]+(?: [^\s:]+)?:\s|\s:?=\s",
            r"\)\s*$",
        ]
        .map(pattern)
    });
    let commas: Vec<usize> = content_lines(text)
        .map(|line| line.matches(',').count())
        .collect();
    has_layout(text)
        || content_lines(text).any(|line| MARKED.is_match(line))
        || continued_lines(text).any(|line| !line.contains(char::is_whitespace))
        || REPEATED.iter().any(|pattern| {
            let mut matching = content_lines(text).filter(|line| pattern.is_match(line));
            matching.nth(1).is_some()
        })
        || commas.len() >= 3 && commas[0] >= 2 && commas.iter().all(|count| *count == commas[0])
}

fn content_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.trim().is_empty())
}

/// The trimmed lines that have another line right below them.
fn continued_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .zip(text.lines().skip(1))
        .map(|(line, next)| (line.trim(), next.trim()))
        .filter(|(line, next)| !line.is_empty() && !next.is_empty())
        .map(|(line, _)| line)
}

/// Paragraphs whose lines were cut to fit a page, as when copying from a PDF. Joining the wrong
/// lines ruins them, so this asks for signs of prose and otherwise says no.
pub fn is_wrapped_prose(text: &str) -> bool {
    if has_line_structure(text) {
        return false;
    }
    let cut = || continued_lines(text).filter(|line| !ends_sentence(line));
    let mut lengths: Vec<usize> = cut().map(|line| line.chars().count()).collect();
    lengths.sort_unstable();
    // Page lines are about equally wide. Korean letters take twice the room of Latin ones.
    let width =
        |line: &str| -> usize { line.chars().map(|c| 1 + usize::from(!c.is_ascii())).sum() };
    let widest = cut().map(width).max().unwrap_or(0);
    let narrowest = cut().map(width).min().unwrap_or(0);
    lengths.len() >= 2
        && lengths[lengths.len() / 2] >= MIN_WRAPPED_LINE
        && narrowest * 2 >= widest
        && paragraphs(text).iter().all(|lines| reads_as_prose(lines))
}

fn paragraphs(text: &str) -> Vec<Vec<&str>> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines
        .split(|line| line.is_empty())
        .filter(|lines| lines.len() > 1)
        .map(<[&str]>::to_vec)
        .collect()
}

/// Titles, addresses and poems have no full sentence, or start their lines with capitals.
fn reads_as_prose(lines: &[&str]) -> bool {
    let has_sentence = lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .any(|word| word.contains(char::is_alphabetic) && ends_sentence(word));
    let starts = |test: fn(char) -> bool| lines[1..].iter().filter(|l| l.starts_with(test)).count();
    let capitals = starts(char::is_uppercase);
    has_sentence && (capitals < 2 || capitals <= starts(char::is_lowercase))
}

fn ends_sentence(line: &str) -> bool {
    line.trim_end_matches(['"', '\'', '”', '’', ')', ']', '」', '』', '》'])
        .ends_with(['.', '!', '?', '。', '…'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(text: &str) -> ContentType {
        classify(text, false).content_type
    }

    #[test]
    fn classifies_by_priority() {
        use ContentType::*;
        for (text, expected) in [
            ("#fff", Color),
            (" #1E90FF ", Color),
            ("#1e90ff80", Color),
            ("#ffff", PlainText),
            ("#ggg", PlainText),
            ("rgb(255, 0, 10)", Color),
            ("rgb(256, 0, 0)", PlainText),
            ("rgba(0,0,0,0.5)", Color),
            ("hsl(210, 50%, 40%)", Color),
            ("hsl(210, 150%, 40%)", PlainText),
            ("1735344000", Timestamp),
            ("1735344000000", Timestamp),
            ("946684800", PlainText),
            ("0946684799", PlainText),
            ("4102444800", PlainText),
            ("173534400", PlainText),
            ("https://example.com/a?b=1", Url),
            ("HTTP://EXAMPLE.COM", Url),
            ("ftp://example.com", PlainText),
            ("https://a.com 그리고 설명", PlainText),
            ("https://a.com\nhttps://b.com", PlainText),
            (r#"{"a":1}"#, CodeJson),
            (" [1, 2] ", CodeJson),
            ("{a:1}", PlainText),
            ("그냥 문장입니다.", PlainText),
        ] {
            assert_eq!(kind(text), expected, "{text}");
        }
    }

    #[test]
    fn html_makes_rich_text_but_specific_types_win() {
        assert_eq!(
            classify("굵은 글씨", true).content_type,
            ContentType::RichText
        );
        assert_eq!(
            classify("https://a.com", true).content_type,
            ContentType::Url
        );
        assert_eq!(
            classify(r#"{"a":1}"#, true).content_type,
            ContentType::CodeJson
        );
    }

    const PDF: &str = "클립보드 기록을 보관하는 도구는 많지만 붙여넣기 전에\r\n내용을 다듬어 주는 도구는 드물다. 그래서 이 문서는 복사한\r\n글을 정리하는 방법을 설명하고 실제로 적용하는 과정을\r\n차례대로 보여 준다.";

    #[test]
    fn detects_wrapped_prose_but_keeps_structured_lines() {
        assert_eq!(kind(PDF), ContentType::RichText);
        for text in [
            "fn main() {\n    println!(\"hello, wide world\");\n    println!(\"bye, wide world\");\n}",
            "- 첫 번째로 해야 하는 꽤 긴 할 일 항목\n- 두 번째로 해야 하는 꽤 긴 할 일 항목\n- 세 번째로 해야 하는 꽤 긴 할 일 항목",
            "1. 첫 번째로 해야 하는 꽤 긴 할 일 항목\n2. 두 번째로 해야 하는 꽤 긴 할 일 항목\n3. 세 번째 항목",
            "이름이 들어가는 칸\t두 번째로 값이 들어가는 칸\n이름이 들어가는 칸\t두 번째로 값이 들어가는 칸\n이름\t값",
            "사과\n배\n포도\n수박",
            "이 줄은 스스로 완결된 하나의 문장입니다.\n이 줄도 스스로 완결된 하나의 문장입니다.\n마지막 줄입니다.",
            "빈 줄로 나뉜 첫 번째 문단의 내용입니다\n\n빈 줄로 나뉜 두 번째 문단의 내용입니다\n\n마지막 문단",
        ] {
            assert_eq!(kind(text), ContentType::PlainText, "{text}");
        }
    }

    #[test]
    fn lines_that_stand_alone_are_not_wrapped_prose() {
        for text in [
            "https://example.com/articles/first\nhttps://example.com/articles/second\nhttps://example.com/articles/third",
            "2026-12-28 10:00:01 INFO server started on 8080\n2026-12-28 10:00:02 INFO client connected\n2026-12-28 10:00:09 WARN client left early",
            "SELECT id, name, created_at, updated_at\nFROM customers AS c, orders AS o\nWHERE c.id = o.customer_id AND o.paid\nORDER BY created_at",
            "npm run build -- --mode production\ncargo test --lib -- --nocapture\ngit push --force-with-lease origin main",
            "src/components/history/List.tsx\nsrc/components/history/Card.tsx\nsrc/components/preview/Diff.tsx",
            "내년도 예산안을 검토하고 부서별 의견을 정리하는 시간\n점심\n상반기 채용 계획을 확정하고 담당자를 새로 정하는 시간\n산책\n마무리",
        ] {
            assert_eq!(kind(text), ContentType::PlainText, "{text}");
        }
    }

    #[test]
    fn wrapped_paragraphs_are_still_found() {
        for text in [
            PDF,
            "The quick brown fox jumps over the lazy dog and then\nruns through the forest until it finally reaches the\nriver where it stops to drink some of the cold water.",
            "이 표준은 2026-12-28 이후에 만든 문서에 적용하며 그 전에\n만든 문서는 담당 부서의 확인을 받은 뒤에 차례대로 바꾸고\n바꾸기 어려운 문서는 따로 목록을 만들어 보관한다.",
        ] {
            assert_eq!(kind(text), ContentType::RichText, "{text}");
        }
    }

    #[test]
    fn metadata_describes_the_value() {
        let meta = |t| {
            serde_json::from_str::<serde_json::Value>(&classify(t, false).metadata_json).unwrap()
        };
        assert_eq!(
            meta("https://Example.com/a"),
            serde_json::json!({ "host": "example.com" })
        );
        assert_eq!(
            meta("1735344000"),
            serde_json::json!({ "epoch_ms": 1735344000000_i64 })
        );
        assert_eq!(
            meta("1735344000123"),
            serde_json::json!({ "epoch_ms": 1735344000123_i64 })
        );
        assert_eq!(meta("글"), serde_json::json!({}));
    }

    #[test]
    fn everyday_lines_are_never_joined() {
        for text in [
            "· 신규 회원 가입 절차 간소화 방안을 마련한다.\n· 결제 수단 추가와 환불 처리를 자동화한다\n· 고객 문의 응답 시간을 절반으로 줄인다.",
            "○신규 회원 가입 절차 간소화 방안 마련\n○결제 수단 추가와 환불 처리 자동화 진행\n○고객 문의 응답 시간을 절반으로 줄인다.",
            "①신규 회원 가입 절차 간소화 방안 마련\n②결제 수단 추가와 환불 처리 자동화 진행\n③고객 문의 응답 시간을 절반으로 줄인다.",
            "가. 신규 회원 가입 절차 간소화 방안 마련\n나. 결제 수단 추가와 환불 처리 자동화 진행\n다. 고객 문의 응답 시간을 절반으로 줄인다.",
            "[홍길동] [오후 3:12] 안녕하세요. 내일 회의 몇 시에 시작하나요\n[김민수] [오후 3:13] 오전 열 시에 삼 층 회의실에서 시작해요\n[홍길동] [오후 3:14] 감사합니다. 그때 봬요",
            "Alice: Hi there. Are you coming to lunch today\nBob: yes, I will be there in about ten minutes\nAlice: great, see you at the usual place then.",
            "df = pd.read_csv('data.csv')\ndf = df.dropna(subset=['age', 'name'])\nprint('All rows were loaded.')",
            "import numpy as np\nfrom pandas import DataFrame\nprint('All rows were loaded.')",
            "# Load the data. Then clean it\nfrom loader import load_rows\nfrom cleaner import clean_rows",
            "sudo apt install nginx\nsudo systemctl enable nginx\nsudo systemctl start nginx",
            "[INFO] Server started. Listening on port 8080\n[INFO] Client connected from the local network\n[WARN] Client left early.",
            "Dec 28 10:00:01 web01 sshd: session opened. User is admin\nDec 28 10:00:02 web01 sshd: session closed for the admin\nDec 28 10:00:09 web01 cron: job finished.",
            "name, city, favourite food\nMina, Seoul, cold noodles\nJames, London, \"Fish and chips.\"",
            "server: main web server in Seoul\ndatabase: replica in the second zone\ncache: shared by both. Restart weekly",
            "Two roads diverged in a yellow wood,\nAnd sorry I could not travel both\nAnd be one traveler, long I stood\nAnd looked down one as far as I could.",
            "나는 오늘도 창가에 앉아 너를 떠올리며 노래하고\n바람은 아무 말 없이 우리의 이름을 싣고 떠나고\n별은 여전히 그 자리에서 조용히 우리를 비추고",
            "1200 North Main St. Apartment 4\nSpringfield, Illinois 62704\nUnited States of America",
            "<li>First item of the list.</li>\n<li>Second item of the list</li>\n<li>Third item of the list</li>",
            "우유와 달걀을 사고 세탁소에 들르기\n보고서 초안을 검토하고 의견 보내기\n치과 예약을 다음 주로 미루기",
        ] {
            assert_eq!(kind(text), ContentType::PlainText, "{text}");
        }
    }
}
