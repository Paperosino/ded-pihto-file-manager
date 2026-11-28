#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

/// Locale-aware formatting shared by QML views (REQ-I18N-011/012/013).
///
/// Exposed to QML as the context property `Format`, like `hicsPalette`. Sizes go through
/// `QLocale::formattedDataSize` with an explicit format (SI by default), and the exact
/// byte count is available separately for the properties view.
class FormatHelper : public QObject
{
    Q_OBJECT

public:
    explicit FormatHelper(QObject* parent = nullptr);

    /// Human-readable size, e.g. `1,5 kB` in `ru` and `1.5 kB` in `en`.
    /// A missing or negative size yields an empty string, never `0 B`.
    Q_INVOKABLE QString dataSize(qint64 bytes) const;

    /// Exact byte count grouped by the locale, e.g. `1 234 567` — never rounded
    /// (REQ-I18N-013).
    Q_INVOKABLE QString exactBytes(qint64 bytes) const;

    /// Integer or decimal number in the current locale.
    Q_INVOKABLE QString number(double value, int decimals = 0) const;

    /// Truncate `text` to `availableWidth` without splitting a grapheme cluster
    /// (REQ-I18N-031). Widths are measured with `TextMetrics` by the caller, so the real
    /// font decides (REQ-I18N-032); the returned string already fits.
    Q_INVOKABLE QString elideToWidth(const QString& text, QVariantList prefixWidths,
                                     qreal availableWidth) const;

    /// Elide a file name so its extension stays visible (REQ-VIEW-021).
    ///
    /// `stemWidths[i]` is the advance width of the first `i` clusters of the stem, so the
    /// caller's font metrics decide what fits; the extension and the ellipsis are always
    /// kept whole when they fit at all.
    Q_INVOKABLE QString elideName(const QString& name, QVariantList stemWidths,
                                  qreal availableWidth) const;

    /// Relative time for `timestamp` (Unix seconds) using the spec's §4.3 thresholds
    /// (REQ-I18N-014). `utcOffsetSeconds` is the caller's offset for that instant, so
    /// day boundaries follow the user's own calendar rather than a 24-hour window.
    Q_INVOKABLE QString relativeTime(qint64 timestamp, int utcOffsetSeconds) const;
};
