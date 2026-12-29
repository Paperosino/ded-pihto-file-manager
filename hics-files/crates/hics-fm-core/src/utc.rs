//! UTC calendar for view grouping and the archive CLI.
use time::UtcDateTime;

// Before 1970 the seconds are floored and the fractional part is positive.
// Keep the original bounds even with time's wider large-dates range.
fn instant(seconds: i64, nanos: u32) -> Option<UtcDateTime> {
    if nanos >= 1_000_000_000 {
        return None;
    }
    let stamp = i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
    let utc = UtcDateTime::from_unix_timestamp_nanos(stamp).ok()?;
    (-262_143..=262_142).contains(&utc.year()).then_some(utc)
}

/// Calendar components for UTC day, month and year groups.
pub fn calendar((seconds, nanos): (i64, u32)) -> Option<(i32, u8, u8)> {
    let utc = instant(seconds, nanos)?;
    Some((utc.year(), utc.month().into(), utc.day()))
}

/// ISO year with a sign outside the four-digit range.
pub fn year_label(year: i32) -> String {
    if (0..=9999).contains(&year) { format!("{year:04}") } else { format!("{year:+05}") }
}

/// Archive entries carry whole seconds. Preserve the CLI's explicit UTC offset.
pub fn archive_timestamp(seconds: i64) -> Option<String> {
    let utc = instant(seconds, 0)?;
    Some(format!(
        "{}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00",
        year_label(utc.year()),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_seconds_keep_all_nine_digits() {
        for (sec, nanos, expected) in [
            (-2, 1, -1_999_999_999),
            (-1, 999_999_999, -1),
            (0, 0, 0),
            (0, 1, 1),
            (1, 123_456_789, 1_123_456_789),
        ] {
            assert_eq!(instant(sec, nanos).map(|d| d.unix_timestamp_nanos()), Some(expected));
        }
        assert_eq!(calendar((-1, 999_999_999)), Some((1969, 12, 31)));
        assert_eq!(calendar((0, 1_000_000_000)), None);
        assert_eq!(calendar((i64::MAX, 0)), None);
        assert_eq!(calendar((i64::MIN, 0)), None);
    }

    #[test]
    fn archive_dates_keep_the_numeric_offset_and_signed_year() {
        for (seconds, label) in [
            (-62_198_755_200, "-0001-01-01T00:00:00+00:00"),
            (-62_167_219_200, "0000-01-01T00:00:00+00:00"),
            (-1, "1969-12-31T23:59:59+00:00"),
            (0, "1970-01-01T00:00:00+00:00"),
            (951_782_400, "2000-02-29T00:00:00+00:00"),
            (253_402_300_800, "+10000-01-01T00:00:00+00:00"),
        ] {
            assert_eq!(archive_timestamp(seconds).as_deref(), Some(label));
        }
    }
}
