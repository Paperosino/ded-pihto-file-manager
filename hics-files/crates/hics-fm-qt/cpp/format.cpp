#include "format.h"
#include "relative_time.h"

#include <QDateTime>
#include <QLocale>
#include <QtGlobal>
#include <QLocale>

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
        bytes, 2, iec ? QLocale::DataSizeTraditionalFormat : QLocale::DataSizeSIFormat);
}

QString FormatHelper::exactBytes(qint64 bytes) const
{
    // REQ-I18N-013: the properties view shows the exact count, grouped by the locale.
    return QLocale().toString(bytes);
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
