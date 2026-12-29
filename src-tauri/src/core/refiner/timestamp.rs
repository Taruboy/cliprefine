//! Shows a timestamp as a date.

use std::fmt::Display;

use chrono::{DateTime, SecondsFormat, TimeZone};

/// The zone is a parameter so that tests do not depend on the computer's setting.
pub fn local<Tz: TimeZone>(epoch_ms: i64, zone: &Tz) -> Option<String>
where
    Tz::Offset: Display,
{
    let time = DateTime::from_timestamp_millis(epoch_ms)?.with_timezone(zone);
    // `%.f` adds nothing to a whole second.
    Some(time.format("%Y-%m-%d %H:%M:%S%.f").to_string())
}

pub fn iso_utc(epoch_ms: i64) -> Option<String> {
    let time = DateTime::from_timestamp_millis(epoch_ms)?;
    Some(time.to_rfc3339_opts(SecondsFormat::AutoSi, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_local_and_utc_time() {
        let seoul = chrono::FixedOffset::east_opt(9 * 3600).unwrap();
        assert_eq!(
            local(1_735_344_000_000, &seoul).as_deref(),
            Some("2024-12-28 09:00:00")
        );
        assert_eq!(
            local(1_735_344_000_120, &seoul).as_deref(),
            Some("2024-12-28 09:00:00.120")
        );
        assert_eq!(
            iso_utc(1_735_344_000_000).as_deref(),
            Some("2024-12-28T00:00:00Z")
        );
        assert_eq!(
            iso_utc(1_735_344_000_123).as_deref(),
            Some("2024-12-28T00:00:00.123Z")
        );
    }
}
