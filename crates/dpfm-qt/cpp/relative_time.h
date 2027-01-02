#pragma once

#include <QString>
#include <cstdint>

#include "rust/cxx.h"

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
                           std::int32_t offsetThen,
                           std::int32_t offsetNow,
                           const QString& clock,
                           const QString& date,
                           const QString& dayMonth,
                           const QString& weekday) noexcept;

/// Byte length of the longest prefix of `text` that keeps whole grapheme clusters and
/// fits `availableWidth` (REQ-I18N-031/032).
///
/// QML measures each prefix with `TextMetrics.advanceWidth` and passes the advances as
/// `prefixWidths`, so the real font decides what fits. The cluster boundaries stay in the
/// tested Rust code (`src/relative_time.rs`).
/// The slice type comes from the cxx bridge; the caller in `format.cpp` builds it.
std::int32_t hics_cluster_cut(const QString& text,
                              rust::Slice<const float> prefixWidths,
                              float availableWidth) noexcept;

/// `name` elided so its extension stays visible (REQ-VIEW-021). Implemented in
/// `src/relative_time.rs`.
QString hics_elide_name(const QString& name,
                        rust::Slice<const float> stemWidths,
                        float availableWidth) noexcept;
