#pragma once

#include <QString>

#include <cstdint>

/// Render `timestamp` relative to `now` using the spec's §4.3 thresholds
/// (REQ-I18N-014/015).
///
/// Declared at global scope to match the header cxx generates for the bridge.
///
/// The bucket and its parameters are decided in Rust (`src/relative_time.rs`), where the
/// thresholds are unit-tested without Qt; this function is that implementation, declared
/// to C++ through the cxx bridge. The sentences come from the catalog, and `clock`,
/// `date` and `weekday` are already formatted by the caller through `QLocale`, so no
/// date pattern is hard-coded here.
QString hics_relative_time(std::int64_t timestamp,
                           std::int64_t now,
                           std::int32_t utcOffsetSeconds,
                           const QString& clock,
                           const QString& date,
                           const QString& weekday) noexcept;

