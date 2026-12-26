//! Relative time for file listings (REQ-I18N-014/015).
//!
//! The thresholds are fixed by docs/spec/21-accessibility-i18n.md §4.3 and are the part
//! that must be testable without Qt: [`bucket`] maps a timestamps pair onto one of the
//! documented [`Bucket`]s. The *text* never lives here — the bucket plus its numeric
//! parameters go to the Qt catalog, so the sentence is translated (REQ-I18N-002).
//!
//! Date formats are produced by the caller from `QLocale`; nothing in this module writes
//! a pattern such as `%d.%m.%Y` (REQ-I18N-015).
use cxx_qt_lib::QString;

/// Seconds in a minute, hour, day and week, named for readability at the call sites.
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const YEAR: i64 = 365 * DAY;

/// One of the spec's relative-time cases.
///
/// Every variant carries exactly what its sentence needs; the Qt layer turns it into a
/// localized string and never recomputes a threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Bucket {
    /// Less than a minute ago, or less than a minute in the future.
    JustNow,
    /// `count` minutes ago (1..59).
    MinutesAgo { minutes: i64 },
    /// `count` minutes in the future (1..59).
    InMinutes { minutes: i64 },
    /// Today, more than a minute ago and less than a day: shown with the local time.
    Today,
    /// Yesterday: shown with the local time.
    Yesterday,
    /// Tomorrow: shown with the local time.
    Tomorrow,
    /// Two to six days away in the past: the weekday name.
    WeekdayAgo,
    /// Two to six days ahead: the weekday name, prefixed with "next".
    WeekdayAhead,
    /// Older than a week, younger than a year: day and month.
    DayAndMonth,
    /// Older than a year, or further in the future: the full locale date.
    FullDate,
}

/// Local calendar day number for `now` and `then`, so "today"/"yesterday" follow the
/// user's own day boundaries rather than a 24-hour window.
#[derive(Debug, Clone, Copy)]
pub struct DayOfEpoch(i64);

/// Split a Unix timestamp into whole days since the epoch plus seconds into the day.
///
/// The caller supplies the local UTC offset for that instant; keeping it a parameter is
/// what makes the day boundaries testable and DST-correct at the call site.
#[must_use]
pub fn day_of_epoch(timestamp: i64, utc_offset_seconds: i64) -> DayOfEpoch {
    let shifted = timestamp.saturating_add(utc_offset_seconds);
    DayOfEpoch(shifted.div_euclid(DAY))
}

/// Classify the difference between `then` and `now`.
///
/// `offset_then` and `offset_now` are the local UTC offsets of the two instants, in
/// seconds, as the caller obtains them from `QLocale`/`QDateTime`. Passing them in keeps
/// this function pure and lets a test pin a DST transition.
#[must_use]
pub fn bucket(then: i64, now: i64, offset_then: i64, offset_now: i64) -> Bucket {
    let delta = now.saturating_sub(then);
    let day_then = day_of_epoch(then, offset_then).0;
    let day_now = day_of_epoch(now, offset_now).0;
    let day_delta = day_now.saturating_sub(day_then);

    if delta < 0 {
        // The future: the spec lists «через пять минут» and «завтра».
        let ahead = delta.saturating_neg();
        if ahead < MINUTE {
            return Bucket::JustNow;
        }
        if ahead < HOUR {
            return Bucket::InMinutes { minutes: ahead / MINUTE };
        }
        // A future instant is on a *later* calendar day, so the distance is negative.
        return match day_delta {
            // One calendar day ahead is «завтра»; two to six is the weekday name.
            -1 => Bucket::Tomorrow,
            -6..=-2 => Bucket::WeekdayAhead,
            _ => Bucket::FullDate,
        };
    }

    if delta < MINUTE {
        return Bucket::JustNow;
    }
    // The spec lists the <60 minute threshold before calendar-day labels.
    if delta < HOUR {
        return Bucket::MinutesAgo { minutes: delta / MINUTE };
    }
    match day_delta {
        0 => Bucket::Today,
        1 => Bucket::Yesterday,
        2..=6 => Bucket::WeekdayAgo,
        _ if delta < YEAR => Bucket::DayAndMonth,
        _ => Bucket::FullDate,
    }
}

/// Message codes for each bucket, translated under the `hics` context.
///
/// The sentence is chosen from the bucket, never recomputed: this keeps the thresholds in
/// one tested place and the text in the catalog (REQ-I18N-002/014).
#[must_use]
pub fn code(bucket: Bucket) -> &'static str {
    match bucket {
        Bucket::JustNow => "relative_just_now",
        Bucket::MinutesAgo { .. } => "relative_minutes_ago_n",
        Bucket::InMinutes { .. } => "relative_in_minutes_n",
        Bucket::Today => "relative_today",
        Bucket::Yesterday => "relative_yesterday",
        Bucket::Tomorrow => "relative_tomorrow",
        Bucket::WeekdayAgo => "relative_weekday_ago",
        Bucket::WeekdayAhead => "relative_weekday_ahead",
        Bucket::DayAndMonth => "relative_day_and_month",
        Bucket::FullDate => "relative_full_date",
    }
}

/// Render `then` relative to `now` for the locale the catalog was loaded for.
///
/// `clock`, `date` and `weekday` are already locale-formatted by the caller (`QLocale`),
/// so no date pattern is hard-coded here (REQ-I18N-015).
#[must_use]
#[allow(clippy::too_many_arguments)] // Explicit calendar offsets and locale-rendered fields cross the Qt boundary.
pub fn text(
    then: i64,
    now: i64,
    offset_then: i64,
    offset_now: i64,
    clock: &QString,
    date: &QString,
    day_month: &QString,
    weekday: &QString,
) -> QString {
    let bucket = bucket(then, now, offset_then, offset_now);
    let code = code(bucket);
    match bucket {
        Bucket::MinutesAgo { minutes } | Bucket::InMinutes { minutes } => {
            crate::model::message(code, &[&minutes.to_string()])
        },
        Bucket::Today | Bucket::Yesterday | Bucket::Tomorrow => {
            crate::model::message(code, &[&clock.to_string()])
        },
        Bucket::WeekdayAgo | Bucket::WeekdayAhead => {
            crate::model::message(code, &[&weekday.to_string()])
        },
        Bucket::DayAndMonth => crate::model::message(code, &[&day_month.to_string()]),
        Bucket::FullDate => crate::model::message(code, &[&date.to_string()]),
        Bucket::JustNow => crate::model::message(code, &[]),
    }
}

/// C++ view of [`text`], used by `Format.relativeTime`.
///
/// A separate bridge because `#[cxx::bridge]` blocks that mix qobjects require `self`
/// receivers; this function is a plain free function.
#[cxx::bridge]
mod cxx_bridge {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("relative_time.h");
    }

    extern "Rust" {
        /// Byte length of the longest prefix that keeps whole clusters (REQ-I18N-031).
        #[cxx_name = "hics_cluster_cut"]
        fn cluster_cut_bridged(text: &QString, prefix_widths: &[f32], available_width: f32) -> i32;
        /// A name elided with its extension kept (REQ-VIEW-021).
        #[cxx_name = "hics_elide_name"]
        fn elide_name_bridged(name: &QString, stem_widths: &[f32], available_width: f32)
        -> QString;
        /// Render `timestamp` relative to `now` with the §4.3 thresholds.
        // Flat CXX ABI: two instants/offsets and four locale-owned renderings.
        #[allow(clippy::too_many_arguments)]
        #[cxx_name = "hics_relative_time"]
        fn render_bridged(
            timestamp: i64,
            now: i64,
            offset_then: i32,
            offset_now: i32,
            clock: &QString,
            date: &QString,
            day_month: &QString,
            weekday: &QString,
        ) -> QString;
    }
}

/// Bridge body for [`elide_name_length`].
fn elide_name_bridged(name: &QString, stem_widths: &[f32], available_width: f32) -> QString {
    elide_name(name, stem_widths, available_width)
}

/// Bridge body for [`cluster_cut`].
fn cluster_cut_bridged(text: &QString, prefix_widths: &[f32], available_width: f32) -> i32 {
    cluster_cut(text, prefix_widths, available_width)
}

/// Bridge body: each instant uses its own local offset, including DST transitions.
#[allow(clippy::too_many_arguments)] // Mirrors the CXX bridge without hiding temporal inputs.
fn render_bridged(
    timestamp: i64,
    now: i64,
    offset_then: i32,
    offset_now: i32,
    clock: &QString,
    date: &QString,
    day_month: &QString,
    weekday: &QString,
) -> QString {
    text(
        timestamp,
        now,
        i64::from(offset_then),
        i64::from(offset_now),
        clock,
        date,
        day_month,
        weekday,
    )
}

/// Byte length of the longest prefix of `text` that keeps whole grapheme clusters and fits
/// `available_width` (REQ-I18N-031/032).
///
/// The QML side measures cluster advances with `TextMetrics.advanceWidth` and passes them
/// as `prefix_widths`, so the real font decides what fits while the cluster boundaries
/// stay in the tested Rust code. `prefix_widths[i]` is the advance of the first `i`
/// clusters.
#[must_use]
pub fn cluster_cut(text: &QString, prefix_widths: &[f32], available_width: f32) -> i32 {
    hics_fm_core::truncate_to_width(&text.to_string(), f64::from(available_width), |prefix| {
        // The callback receives a prefix, whose cluster count indexes `prefix_widths`.
        let clusters = hics_fm_core::cluster_boundaries(prefix).len().saturating_sub(1);
        prefix_widths.get(clusters).copied().map_or(f64::INFINITY, f64::from)
    })
    .try_into()
    .unwrap_or(-1)
}

/// `name` elided so its extension stays visible (REQ-VIEW-021); unchanged when it fits.
///
/// `stem_widths[i]` is the advance of the first `i` clusters of the *stem*, measured by
/// the caller with `TextMetrics`. Everything else — the extension and the ellipsis — costs
/// one cluster each in the same monospace-like estimate, which is what keeps this function
/// free of font access while still honouring the caller's measurements for the part that
/// actually varies in length.
#[must_use]
pub fn elide_name(name: &QString, stem_widths: &[f32], available_width: f32) -> QString {
    let text = name.to_string();
    let (stem, _) = hics_fm_core::split_extension(&text);
    let stem_clusters = hics_fm_core::cluster_boundaries(stem).len().saturating_sub(1);
    // One cluster of the stem, used as the price of a character in the suffix.
    let cluster_width = if stem_clusters > 0 {
        stem_widths.get(stem_clusters).copied().unwrap_or(0.0) / stem_clusters as f32
    } else {
        stem_widths.get(1).copied().unwrap_or(1.0)
    };
    let elided = hics_fm_core::elide_name(&text, f64::from(available_width), |prefix| {
        // A prefix of the stem is measured from the caller's table; any other string (the
        // ellipsis, the extension) is priced per cluster, and the full name is the stem
        // plus the suffix.
        let clusters = hics_fm_core::cluster_boundaries(prefix).len().saturating_sub(1);
        if prefix != stem && !stem.starts_with(prefix) {
            return f64::from(clusters as f32 * cluster_width);
        }
        if clusters <= stem_clusters {
            return stem_widths.get(clusters).copied().map_or(f64::INFINITY, f64::from);
        }
        let stem_width = stem_widths.get(stem_clusters).copied().unwrap_or(0.0);
        f64::from(stem_width) + f64::from((clusters - stem_clusters) as f32 * cluster_width)
    });
    // The elided text is returned whole: a byte length would slice the *original* name in
    // C++, which loses the ellipsis and the extension both.
    QString::from(&elided)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed "now": 2026-11-28 12:00:00 UTC.
    const NOW: i64 = 1_795_867_200;

    fn at(seconds_from_now: i64) -> Bucket {
        bucket(NOW + seconds_from_now, NOW, 0, 0)
    }

    #[test]
    fn thresholds_match_the_specification_table() {
        // “< 60 с — «только что»”
        assert_eq!(at(-59), Bucket::JustNow);
        assert_eq!(at(-1), Bucket::JustNow);
        assert_eq!(at(0), Bucket::JustNow);
        assert_eq!(at(59), Bucket::JustNow);
        // “< 60 мин — «N минут назад»”
        assert_eq!(at(-60), Bucket::MinutesAgo { minutes: 1 });
        assert_eq!(at(-59 * 60), Bucket::MinutesAgo { minutes: 59 });
        // Same day beyond an hour is “сегодня, 14:32”.
        assert_eq!(at(-HOUR), Bucket::Today);
        // One calendar day back is “вчера, 14:32”.
        assert_eq!(at(-DAY), Bucket::Yesterday);
        // Two to six days back is the weekday name.
        assert_eq!(at(-2 * DAY), Bucket::WeekdayAgo);
        assert_eq!(at(-6 * DAY), Bucket::WeekdayAgo);
        // Older than a week is “12 ноября”, older than a year the full date.
        assert_eq!(at(-7 * DAY), Bucket::DayAndMonth);
        assert_eq!(at(-364 * DAY), Bucket::DayAndMonth);
        assert_eq!(at(-365 * DAY), Bucket::FullDate);
    }

    #[test]
    fn future_times_use_their_own_cases() {
        assert_eq!(at(59), Bucket::JustNow);
        assert_eq!(at(5 * 60), Bucket::InMinutes { minutes: 5 });
        assert_eq!(at(DAY), Bucket::Tomorrow);
        assert_eq!(at(2 * DAY), Bucket::WeekdayAhead);
        assert_eq!(at(3 * DAY), Bucket::WeekdayAhead);
        assert_eq!(at(30 * DAY), Bucket::FullDate);
    }

    #[test]
    fn days_are_calendar_days_not_24_hour_windows() {
        // Minute thresholds take precedence even across midnight; older instants
        // use calendar days rather than rolling 24-hour windows.
        let offset = 3 * 3600;
        // Local midnight of NOW's day, then 30 minutes into it.
        let local_midnight = (NOW).div_euclid(DAY) * DAY - offset;
        let now = local_midnight + 30 * MINUTE;
        let then = now - 40 * MINUTE;
        assert_eq!(bucket(then, now, offset, offset), Bucket::MinutesAgo { minutes: 40 });
        assert_eq!(bucket(now - 2 * HOUR, now, offset, offset), Bucket::Yesterday);
    }

    #[test]
    fn a_dst_shaped_offset_change_does_not_shift_the_day() {
        // The same local clock time on two days whose UTC offsets differ by an hour must
        // still be classified as one day apart.
        let now = 1_795_867_200;
        let then = now - DAY;
        assert_eq!(bucket(then, now, 3600, 7200), Bucket::Yesterday);
    }
}
