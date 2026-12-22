//! UTC stamps.

use jiff::{tz::TimeZone, Timestamp};

/// Today's UTC date as `YYYY-MM-DD`.
pub fn today() -> String {
    date(Timestamp::now())
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now() -> String {
    stamp(Timestamp::now())
}

fn date(t: Timestamp) -> String {
    t.to_zoned_datetime(TimeZone::UTC).date().to_string()
}

fn stamp(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_and_right_across_leap_days() {
        let at = |secs: i64| Timestamp::from_second(secs).unwrap();
        assert_eq!(date(at(0)), "1970-01-01");
        assert_eq!(date(at(11_016 * 86_400)), "2000-02-29");
        assert_eq!(stamp(at(20_757 * 86_400 + 3_723)), "2026-10-31T01:02:03Z");
        assert_eq!(now().len(), "2026-10-31T01:02:03Z".len());
    }
}
