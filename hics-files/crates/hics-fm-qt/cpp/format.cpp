#include "format.h"
#include "relative_time.h"

#include <QDateTime>
#include <QLocale>
#include <QtGlobal>
#include <limits>
#include <cmath>

FormatHelper::FormatHelper(QObject* parent)
    : QObject(parent)
{
}

QString FormatHelper::dataSize(qint64 bytes) const
{
    if (bytes < 0)
        return {};
    // REQ-I18N-012: an explicit format is required, so the unit system never depends on
    // an implicit default. SI is the documented default (1 kB = 1000 B), matching what
    // drive capacities and most desktops show; `iec` (1 KiB = 1024 B) is opt-in.
    const bool iec = qEnvironmentVariable("HICS_FM_SIZE_UNITS").compare(
                         QLatin1String("iec"), Qt::CaseInsensitive)
        == 0;
    return QLocale().formattedDataSize(
        bytes, 2, iec ? QLocale::DataSizeIecFormat : QLocale::DataSizeSIFormat);
}

QString FormatHelper::exactBytes(qint64 bytes) const
{
    // REQ-I18N-013: the properties view shows the exact count, grouped by the locale.
    return bytes < 0 ? QString() : QLocale().toString(bytes);
}

namespace {
using ByteCount = unsigned __int128;
bool parseByteCount(const QString& decimal, ByteCount& value) {
    if (decimal.isEmpty() || decimal.size() > 39) return false;
    value = 0;
    constexpr ByteCount maximum = ~ByteCount(0);
    for (const auto character : decimal) {
        if (character < QLatin1Char('0') || character > QLatin1Char('9')) return false;
        const unsigned digit = character.unicode() - u'0';
        if (value > (maximum - digit) / 10) return false;
        value = value * 10 + digit;
    }
    return true;
}
QString asciiDecimal(ByteCount value) {
    if (value == 0) return QStringLiteral("0");
    QString result;
    while (value) { result.prepend(QChar(static_cast<char16_t>(u'0' + unsigned(value % 10)))); value /= 10; }
    return result;
}
bool useIec() {
    return qEnvironmentVariable("HICS_FM_SIZE_UNITS").compare(QLatin1String("iec"), Qt::CaseInsensitive) == 0;
}
QString qtUnit(const QLocale& locale, qint64 oneUnit, bool iec) {
    const auto example = locale.formattedDataSize(oneUnit, 2, iec ? QLocale::DataSizeIecFormat : QLocale::DataSizeSIFormat);
    for (qsizetype i = 0; i < example.size(); ++i)
        if (example.at(i).isSpace()) return example.mid(i).trimmed();
    return {}; // Never invent or silently substitute an unlocalized unit.
}
}
QString FormatHelper::dataSizeText(const QString& decimal) const
{
    ByteCount bytes;
    if (!parseByteCount(decimal, bytes)) return {};
    if (bytes <= ByteCount(std::numeric_limits<qint64>::max()))
        return dataSize(static_cast<qint64>(bytes));
    const bool iec = useIec();
    const quint64 base = iec ? 1024 : 1000;
    // Qt exposes localized units through EB/EiB. Keep those units for larger
    // u128 totals, using a compact localized scientific approximation when needed.
    quint64 divisor = 1;
    for (int exponent = 0; exponent < 6; ++exponent) divisor *= base;
    const ByteCount whole = bytes / divisor;
    const quint64 remainder = static_cast<quint64>(bytes % divisor);
    const double scaled = static_cast<double>(whole) + double(remainder) / double(divisor);
    const QLocale locale;
    const QString unit = qtUnit(locale, static_cast<qint64>(divisor), iec);
    if (unit.isEmpty()) return {};
    const QString number = scaled < 1000000 ? locale.toString(scaled, 'f', 2) : locale.toString(scaled, 'g', 4);
    return number + QLatin1Char(' ') + unit;
}
QString FormatHelper::dataRate(double bytesPerSecond) const
{
    if (!std::isfinite(bytesPerSecond) || bytesPerSecond <= 0) return {};
    const QString size = dataSizeText(QString::number(std::floor(bytesPerSecond), 'f', 0));
    return size.isEmpty() ? QString() : tr("%1/s").arg(size);
}
QString FormatHelper::exactBytesText(const QString& decimal) const
{
    ByteCount bytes;
    if (!parseByteCount(decimal, bytes)) return {};
    const QLocale locale;
    if (bytes <= ByteCount(std::numeric_limits<qulonglong>::max()))
        return locale.toString(static_cast<qulonglong>(bytes));
    const QString ascii = asciiDecimal(bytes);
    const QString separator = locale.groupSeparator();
    // Infer the locale's primary/secondary grouping from Qt rather than assuming
    // western groups of three (some locales use 3,2,2...). Respect grouping off.
    const auto groups = locale.toString(std::numeric_limits<qulonglong>::max()).split(separator);
    const qsizetype primary = groups.size() > 1 ? groups.last().size() : 0;
    const qsizetype secondary = groups.size() > 2 ? groups.at(groups.size()-2).size() : primary;
    QString result;
    for (qsizetype index = 0; index < ascii.size(); ++index) {
        const qsizetype remaining = ascii.size() - index;
        if (index > 0 && primary > 0 && (remaining == primary || (remaining > primary && secondary > 0 && (remaining-primary) % secondary == 0))) result += separator;
        result += locale.toString(qulonglong(ascii.at(index).unicode() - u'0'));
    }
    return result;
}

QString FormatHelper::number(double value, int decimals) const
{
    return QLocale().toString(value, 'f', decimals);
}

QString FormatHelper::elideToWidth(const QString& text, QVariantList prefixWidths,
                                   qreal availableWidth) const
{
    if (availableWidth <= 0)
        return {};
    if (prefixWidths.isEmpty())
        return text;
    QVector<float> widths;
    widths.reserve(prefixWidths.size());
    for (const auto& value : prefixWidths)
        widths.append(static_cast<float>(value.toDouble()));
    // Reserve one cluster of the budget for the ellipsis, otherwise the result is wider
    // than the space it was asked to fit (the ellipsis is not free).
    const float perCluster = widths.size() > 1
        ? widths.at(static_cast<int>(widths.size()) - 1) / static_cast<float>(widths.size() - 1)
        : 0.0F;
    const int cut = hics_cluster_cut(
        text, rust::Slice<const float>(widths.constData(), static_cast<std::size_t>(widths.size())),
        static_cast<float>(availableWidth) - perCluster);
    if (cut <= 0)
        return text;
    if (cut >= text.size())
        return text;
    // `cut` is a byte offset inside the UTF-8 text; QString is UTF-16, so the prefix is
    // taken from the same UTF-8 bytes to keep the boundary exact.
    const QByteArray utf8 = text.toUtf8();
    return QString::fromUtf8(utf8.constData(), cut) + QStringLiteral("\u2026");
}

QString FormatHelper::elideName(const QString& name, QVariantList stemWidths,
                                qreal availableWidth) const
{
    if (availableWidth <= 0)
        return {};
    QVector<float> widths;
    widths.reserve(stemWidths.size());
    for (const auto& value : stemWidths)
        widths.append(static_cast<float>(value.toDouble()));
    return hics_elide_name(
        name, rust::Slice<const float>(widths.constData(), static_cast<std::size_t>(widths.size())),
        static_cast<float>(availableWidth));
}

QString FormatHelper::relativeTime(qint64 timestamp, int utcOffsetSeconds) const
{
    // The bucket and its parameters come from the Rust layer, which owns the tested
    // thresholds; this function only formats the clock, date and weekday names the
    // sentence needs, and those always go through QLocale (REQ-I18N-015).
    const QDateTime moment = QDateTime::fromSecsSinceEpoch(timestamp);
    const QLocale locale;
    return hics_relative_time(
        timestamp,
        QDateTime::currentSecsSinceEpoch(),
        utcOffsetSeconds,
        locale.toString(moment.time(), QLocale::ShortFormat),
        locale.toString(moment.date(), QLocale::ShortFormat),
        locale.dayName(moment.date().dayOfWeek(), QLocale::LongFormat));
}
