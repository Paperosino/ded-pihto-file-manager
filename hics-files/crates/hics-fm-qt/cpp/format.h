#pragma once

#include <QObject>
#include <QJSValue>
#include <QSize>
#include <QLocale>
#include <optional>
#include <QFont>
#include <QColor>
#include <QString>
#include <QVariantList>
#include <QTimer>
#include <chrono>

/// Locale-aware formatting shared by QML views (REQ-I18N-011/012/013).
///
/// Exposed to QML as the context property `Format`, like `hicsPalette`. Sizes go through
/// `QLocale::formattedDataSize` with an explicit format (SI by default), and the exact
/// byte count is available separately for the properties view.
class FormatHelper : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool touchScreen READ touchScreen NOTIFY touchScreenChanged)
    Q_PROPERTY(qint64 clockSeconds READ clockSeconds NOTIFY clockChanged)

public:
    /// Offer an immutable local URI snapshot to the platform's copy-only data device.
    bool touchScreen() const;
    Q_INVOKABLE void inspectRepository(const QString& uri, const QString& key, QJSValue ready);
    Q_INVOKABLE void stopInspector();
    Q_INVOKABLE void shareDevices(QJSValue ready);
    Q_INVOKABLE void shareDevice(const QString& device, const QString& uri, QJSValue ready);
    Q_INVOKABLE void prepareExternalMember(const QString& uri, QJSValue ready);
    Q_INVOKABLE QString webDrop(const QString& raw) const;
    Q_INVOKABLE QString webHost(const QString& raw) const;
    Q_INVOKABLE bool openWebDrop(const QString& raw) const;
    Q_INVOKABLE bool dragFiles(const QStringList& entries, const QColor& surface, const QColor& ink);
    Q_INVOKABLE bool dragTab(QObject* owner, const QString& uri, const QColor& surface, const QColor& ink);
    Q_INVOKABLE void copyPlainPath(const QString& path) const;
    Q_INVOKABLE bool copyTab(QObject* owner, const QString& uri);
    Q_INVOKABLE bool pasteTab(QObject* owner);
    Q_INVOKABLE void registerWindowIndex(QObject* picker);
    Q_INVOKABLE void scanWindows(bool active);
    Q_INVOKABLE void selectWindowTab(const QString& owner, const QString& token);
    Q_INVOKABLE void observeDragWindow(QObject* window);
    Q_INVOKABLE double dragClockMs() const {
        using namespace std::chrono;
        return duration<double, std::milli>(steady_clock::now().time_since_epoch()).count();
    }
    Q_INVOKABLE int dragModifiers() const { return m_dragModifiers; }
    explicit FormatHelper(QObject* parent = nullptr);
    void setDateLocale(const QLocale& locale) { m_dateLocale = locale; }

    /// Human-readable size, e.g. `1,5 kB` in `ru` and `1.5 kB` in `en`.
    /// A missing or negative size yields an empty string, never `0 B`.
    Q_INVOKABLE QString dataSize(qint64 bytes) const;
    /// The displayed size already includes every digit and the localized unit.
    Q_INVOKABLE QSize availableSize(QObject* window) const;
    Q_INVOKABLE bool usesExactSizes() const;
    Q_INVOKABLE QString sizeUnitName() const;
    void setSizePreference(const QString& name) { m_sizePreference = name; }

    Q_INVOKABLE void highlightRename(QObject* target, const QString& before, const QString& after,
                                     const QColor& foreground, bool original) const;

    /// Substitute all user strings at once. A filename such as "%2" must
    /// never be reinterpreted as a placeholder for a later argument.
    Q_INVOKABLE QString pair(const QString& pattern, const QString& first, const QString& second) const {
        return pattern.arg(first, second);
    }

    /// Human-readable unsigned u128 decimal size. Invalid/missing input stays unknown.
    /// Only the displayed approximation is rounded; the decimal source is never converted by JS.
    Q_INVOKABLE QString dataSizeText(const QString& decimal) const;
    /// Compare a shortfall in one shared unit, without rounding both values to equality.
    Q_INVOKABLE QStringList spacePair(const QString& required, const QString& available) const;

    /// Approximate telemetry rate, using the same SI/IEC policy and localized size units.
    Q_INVOKABLE QString dataRate(double bytesPerSecond) const;

    /// Exact byte count grouped by the locale, e.g. `1 234 567` — never rounded
    /// (REQ-I18N-013).
    Q_INVOKABLE QString exactBytes(qint64 bytes) const;

    /// Locale-group an exact unsigned decimal byte count without JavaScript Number.
    /// Empty, signed, nondecimal or out-of-u128-range input yields an empty string.
    Q_INVOKABLE QString exactBytesText(const QString& decimal) const;

    /// Integer or decimal number in the current locale.
    Q_INVOKABLE void checkDesktopKeys(const QVariantList& rows);
    Q_INVOKABLE QString shortcutSheet(const QVariantList& rows) const;
    Q_INVOKABLE QString chord(int key, int modifiers) const;
    Q_INVOKABLE QStringList portableKeys(const QStringList& keys, const QStringList& fallback) const;
    Q_INVOKABLE QString displayName(const QString& value) const;
    // Link payloads are literal filesystem strings, even if they look like URIs.
    Q_INVOKABLE QString displayLiteralPath(const QString& value) const;
    Q_INVOKABLE QString displayLocation(const QString& uri) const;
    Q_INVOKABLE QString plainLocalPath(const QString& uri) const;
    Q_INVOKABLE QString displayPath(const QString& value) const;
    Q_INVOKABLE QString number(double value, int decimals = 0) const;

    /// Truncate `text` to `availableWidth` without splitting a grapheme cluster
    /// (REQ-I18N-031). Widths are measured with `TextMetrics` by the caller, so the real
    /// font decides (REQ-I18N-032); the returned string already fits.
    Q_INVOKABLE QString elideToWidth(const QString& text, QVariantList prefixWidths,
                                     qreal availableWidth) const;

    /// Fit the full shaped caption, preserving grapheme boundaries and the suffix.
    Q_INVOKABLE QString fileCaption(const QString& name, const QFont& font, qreal width, const QJSValue& model, int row, int count, const QString& uri, bool twoLines, bool thirdLine = false) const;
    Q_INVOKABLE QString elideName(const QString& name, const QFont& font, qreal availableWidth) const;

    /// Shared lazy clock: one 30-second single-shot while views consume it.
    qint64 clockSeconds() const;

    /// Unix seconds; `now == 0` uses the system clock. Each instant uses the local
    /// timezone offset for its own date (including DST), never a caller offset.
    Q_INVOKABLE QString relativeTime(qint64 timestamp, qint64 now = 0) const;

    /// Localized local timestamp, preserving backend nanoseconds and UTC offset.
    Q_INVOKABLE QString exactTime(qint64 timestamp, quint32 nanoseconds = 0) const;
    Q_INVOKABLE QString exactTimeText(const QString& seconds, quint32 nanoseconds = 0) const;
    Q_INVOKABLE QString relativeTimeText(const QString& seconds, qint64 now = 0) const;

signals:
    void windowRows(const QString& owner, const QString& rows);
    void selectionResult(bool accepted);
    void tabDropped(QObject* owner, const QString& uri);
    void touchScreenChanged();
    void clockChanged();

private:
    class QProcess* m_inspector = nullptr;
    class WindowIndex* m_index = nullptr;
    bool receiveTab(QObject* owner, const QString& format, bool commit);
    bool m_receivingTab = false;
    bool m_touchSeen = false;
    bool eventFilter(QObject*, QEvent*) override;
    int m_dragModifiers = 0;
    QString m_sizePreference;
    std::optional<QLocale> m_dateLocale;
    mutable QTimer m_clock;
};
