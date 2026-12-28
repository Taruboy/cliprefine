//! Reads and converts colors.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Copy)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: Option<u8>,
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is a valid constant")
}

/// Reads HEX, RGB and HSL notation. Numbers out of range make no color.
pub fn parse(text: &str) -> Option<Color> {
    static HEX: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$"));
    static RGB: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?ix)^rgba?\(\s*(\d{1,3})(?:\s*,\s*|\s+)(\d{1,3})(?:\s*,\s*|\s+)(\d{1,3})
              \s*(?:[,/]\s*(\d*\.?\d+)(%?)\s*)?\)$",
        )
    });
    static HSL: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?ix)^hsla?\(\s*(\d{1,3}(?:\.\d+)?)(?:deg)?(?:\s*,\s*|\s+)
              (\d{1,3}(?:\.\d+)?)%(?:\s*,\s*|\s+)(\d{1,3}(?:\.\d+)?)%
              \s*(?:[,/]\s*(\d*\.?\d+)(%?)\s*)?\)$",
        )
    });
    let text = text.trim();
    if HEX.is_match(text) {
        return parse_hex(&text[1..]);
    }
    let (captures, limits) = if let Some(captures) = RGB.captures(text) {
        (captures, [255.0; 3])
    } else {
        (HSL.captures(text)?, [360.0, 100.0, 100.0])
    };
    let number = |index: usize, limit: f64| {
        let value: f64 = captures[index].parse().ok()?;
        (value <= limit).then_some(value)
    };
    let [x, y, z] = [
        number(1, limits[0])?,
        number(2, limits[1])?,
        number(3, limits[2])?,
    ];
    let a = match captures.get(4) {
        Some(_) => {
            let limit = if captures[5].is_empty() { 1.0 } else { 100.0 };
            Some((number(4, limit)? / limit * 255.0).round() as u8)
        }
        None => None,
    };
    let [r, g, b] = if limits[0] == 255.0 {
        [x as u8, y as u8, z as u8]
    } else {
        hsl_to_rgb(x, y / 100.0, z / 100.0)
    };
    Some(Color { r, g, b, a })
}

fn parse_hex(digits: &str) -> Option<Color> {
    let digits = if digits.len() == 3 {
        digits.chars().flat_map(|digit| [digit, digit]).collect()
    } else {
        digits.to_owned()
    };
    let byte = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    Some(Color {
        r: byte(0)?,
        g: byte(2)?,
        b: byte(4)?,
        a: byte(6),
    })
}

/// Turns HEX into RGB notation, and everything else into HEX.
pub fn toggle(text: &str) -> Option<String> {
    let color = parse(text)?;
    if !text.trim().starts_with('#') {
        return Some(format!("#{}", hex(color)));
    }
    let Color { r, g, b, a } = color;
    Some(match a {
        Some(a) => format!("rgba({r}, {g}, {b}, {})", alpha(a)),
        None => format!("rgb({r}, {g}, {b})"),
    })
}

/// There is nothing to gain from rewriting HSL as HSL, and rounding could change it.
pub fn hsl(text: &str) -> Option<String> {
    if text.trim_start().to_ascii_lowercase().starts_with("hsl") {
        return None;
    }
    let color = parse(text)?;
    let [h, s, l] = rgb_to_hsl(color);
    Some(match color.a {
        Some(a) => format!("hsla({h}, {s}%, {l}%, {})", alpha(a)),
        None => format!("hsl({h}, {s}%, {l}%)"),
    })
}

pub fn hex_no_hash(text: &str) -> Option<String> {
    parse(text).map(hex)
}

fn hex(Color { r, g, b, a }: Color) -> String {
    let a = a.map(|a| format!("{a:02X}")).unwrap_or_default();
    format!("{r:02X}{g:02X}{b:02X}{a}")
}

/// Three decimals are enough to get back the same byte.
fn alpha(a: u8) -> String {
    let text = format!("{:.3}", f64::from(a) / 255.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    let spread = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + h / 30.0) % 12.0;
        let value = l - spread * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (value * 255.0).round() as u8
    })
}

fn rgb_to_hsl(Color { r, g, b, .. }: Color) -> [u32; 3] {
    let [r, g, b] = [r, g, b].map(|part| f64::from(part) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (range, l) = (max - min, (max + min) / 2.0);
    if range == 0.0 {
        return [0, 0, (l * 100.0).round() as u32];
    }
    let s = range / (1.0 - (2.0 * l - 1.0).abs());
    let sixth = if max == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    [
        (sixth * 60.0).round() as u32 % 360,
        (s * 100.0).round() as u32,
        (l * 100.0).round() as u32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_colors_and_keeps_transparency() {
        for (before, after) in [
            ("#1e90ff", "rgb(30, 144, 255)"),
            ("#FFF", "rgb(255, 255, 255)"),
            ("#1e90ff80", "rgba(30, 144, 255, 0.502)"),
            ("rgb(30, 144, 255)", "#1E90FF"),
            ("rgba(30, 144, 255, 0.502)", "#1E90FF80"),
            ("rgba(0,0,0,50%)", "#00000080"),
            ("hsl(210, 50%, 40%)", "#336699"),
            ("hsl(360 100% 50% / 1)", "#FF0000FF"),
        ] {
            assert_eq!(toggle(before).as_deref(), Some(after), "{before}");
        }
        assert_eq!(hsl("#1E90FF").as_deref(), Some("hsl(210, 100%, 56%)"));
        assert_eq!(hsl("#00000080").as_deref(), Some("hsla(0, 0%, 0%, 0.502)"));
        assert_eq!(hex_no_hash("rgb(30, 144, 255)").as_deref(), Some("1E90FF"));
        assert_eq!(toggle("rgb(256, 0, 0)"), None);
    }

    #[test]
    fn every_transparency_survives_a_round_trip() {
        for a in 0..=255_u8 {
            let hex = format!("#102030{a:02X}");
            assert_eq!(toggle(&toggle(&hex).unwrap()), Some(hex));
        }
    }
}
