//! Refines web addresses.

use percent_encoding::percent_decode_str;
use url::Url;

const TRACKING: [&str; 6] = ["fbclid", "gclid", "igshid", "mc_cid", "mc_eid", "yclid"];
/// Elsewhere "si" may carry meaning, so it is only removed on these sites.
const SHARE_ID_SITES: [&str; 3] = ["youtube.com", "youtu.be", "open.spotify.com"];

/// Cuts out tracking parameters and leaves every other character as it was.
pub fn clean(text: &str) -> String {
    let url = text.trim();
    let (address, fragment) = url.split_at(url.find('#').unwrap_or(url.len()));
    let Some((base, query)) = address.split_once('?') else {
        return text.to_owned();
    };
    let has_share_id = Url::parse(url).is_ok_and(|url| {
        url.host_str().is_some_and(|host| {
            SHARE_ID_SITES.iter().any(|site| {
                host.strip_suffix(site)
                    .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
            })
        })
    });
    let is_tracking = |parameter: &&str| {
        let name = parameter.split('=').next().unwrap_or_default();
        let name = name.to_ascii_lowercase();
        name.starts_with("utm_")
            || TRACKING.contains(&name.as_str())
            || has_share_id && name == "si"
    };
    if !query.split('&').any(|parameter| is_tracking(&parameter)) {
        return text.to_owned();
    }
    let kept: Vec<&str> = query.split('&').filter(|p| !is_tracking(p)).collect();
    let kept = kept.join("&");
    let mark = if kept.is_empty() { "" } else { "?" };
    format!("{base}{mark}{kept}{fragment}")
}

pub fn markdown(text: &str) -> Option<String> {
    let host = Url::parse(text.trim()).ok()?.host_str()?.to_owned();
    // An unescaped parenthesis would end the link early.
    let target = clean(text).trim().replace('(', "%28").replace(')', "%29");
    Some(format!("[{host}]({target})"))
}

pub fn decode(text: &str) -> Option<String> {
    let decoded = percent_decode_str(text).decode_utf8().ok()?;
    Some(decoded.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_tracking_parameters() {
        for (before, after) in [
            (
                "https://example.com/a?utm_source=x&id=1",
                "https://example.com/a?id=1",
            ),
            (
                "https://youtu.be/abc?si=xyz&t=90",
                "https://youtu.be/abc?t=90",
            ),
            (
                "https://music.youtube.com/watch?v=1&si=2",
                "https://music.youtube.com/watch?v=1",
            ),
            (
                "https://open.spotify.com/track/1?si=2",
                "https://open.spotify.com/track/1",
            ),
            (
                "https://github.com/o/r/blob/x?ref=dev&utm_source=a",
                "https://github.com/o/r/blob/x?ref=dev",
            ),
            (
                "https://example.com?UTM_Source=a&fbclid=b#top",
                "https://example.com#top",
            ),
            (
                "https://a.com/?gclid=1&q=a%20b+c&igshid=2&mc_cid=3&mc_eid=4&yclid=5",
                "https://a.com/?q=a%20b+c",
            ),
        ] {
            assert_eq!(clean(before), after);
        }
    }

    #[test]
    fn leaves_every_other_url_untouched() {
        for url in [
            "https://example.com/?si=1",
            "https://notyoutube.com/?si=1",
            "https://a.com/?ref=x&utm=1&utmost=2",
            "https://a.com/?b=2&&a=1&",
            "https://a.com/?q=한글+값&x=%7E",
            "https://a.com/#utm_source=x",
            "https://a.com/?",
            " https://a.com/?a=1 ",
            "HTTPS://A.com:443/../b?c",
        ] {
            assert_eq!(clean(url), url);
        }
    }

    #[test]
    fn builds_markdown_links_and_readable_addresses() {
        assert_eq!(
            markdown("https://ko.wikipedia.org/wiki/A_(B)?utm_source=x").as_deref(),
            Some("[ko.wikipedia.org](https://ko.wikipedia.org/wiki/A_%28B%29)")
        );
        assert_eq!(
            decode("https://a.com/%ED%95%9C?q=a%20b").as_deref(),
            Some("https://a.com/한?q=a b")
        );
        assert_eq!(decode("https://a.com/%FF"), None);
    }
}
