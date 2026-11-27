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
