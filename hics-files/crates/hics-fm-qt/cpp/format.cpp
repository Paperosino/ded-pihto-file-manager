#include <QAbstractItemModel>
#include <QKeySequence>
#include "format.h"
#include "filename_clipboard_reader.h"
#include <QFontMetricsF>
#include <QTextBoundaryFinder>
#include "relative_time.h"

#include <QDateTime>
#include <QGuiApplication>
#include <QWindow>
#include <QDropEvent>
#include <QScreen>
#include <QRegularExpression>
#include <QLocale>
#include <QtGlobal>
#include <limits>
#include <cmath>

#include "hics-fm-qt/src/clipboard.cxx.h"
#include <QStandardPaths>
#include <QFutureWatcher>
#include <QPointer>
#include <QtConcurrent/QtConcurrentRun>

#include <QQuickTextDocument>
#include <QSyntaxHighlighter>
#include <QTextBlock>

namespace {
// Positions are UTF-16 offsets in the plain, bidi-isolated preview. Never parse names as HTML.
class RenameHighlight final : public QSyntaxHighlighter {
public:
    explicit RenameHighlight(QTextDocument* document) : QSyntaxHighlighter(document) {
        setObjectName(QStringLiteral("batchRenameHighlight"));
    }

    void update(const QString& before, const QString& after, const QColor& foreground, bool original) {
        spans.clear();
        // A single FSI/PDI-isolated name per document. Negative offsets suppress the other side.
        const int left = original ? 1 : -1;
        const int right = original ? -1 : 1;
        const auto leftExt = extension(before);
        const auto rightExt = extension(after);
        compare(QStringView(before).first(leftExt), QStringView(after).first(rightExt),
                left, right, false);
        compare(QStringView(before).sliced(leftExt), QStringView(after).sliced(rightExt),
                original ? left + leftExt : -1, original ? -1 : right + rightExt, true);
        ink = foreground;
        rehighlight();
    }

protected:
    void highlightBlock(const QString& text) override {
        for (const auto& span : spans) {
            const int start = span.start - currentBlock().position();
            if (start < 0 || start + span.length > text.size())
                continue;
            QTextCharFormat style;
            if (span.extension)
                style.setFontItalic(true);
            if (span.changed) {
                style.setForeground(ink);
                style.setFontWeight(QFont::Bold);
                style.setFontUnderline(true);
            }
            setFormat(start, span.length, style);
        }
    }

private:
    struct Span { int start, length; bool extension, changed; };
    QList<Span> spans;
    QColor ink;

    static int extension(const QString& name) {
        const auto dot = name.lastIndexOf('.');
        if (dot <= 0 || dot + 1 == name.size())
            return name.size();
        QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, name);
        finder.setPosition(dot);
        return finder.isAtBoundary() ? dot : name.size();
    }

    static QList<QStringView> clusters(QStringView value) {
        QList<QStringView> parts;
        QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, value);
        qsizetype start = 0;
        for (auto end = finder.toNextBoundary(); end >= 0; end = finder.toNextBoundary()) {
            parts.append(value.sliced(start, end - start));
            start = end;
        }
        return parts;
    }

    void compare(QStringView oldName, QStringView newName, int left, int right, bool ext) {
        const auto a = clusters(oldName), b = clusters(newName);
        // Preserve unchanged islands between edits, including multi-code-point graphemes.
        QVector<bool> oldChanged(a.size(), true), newChanged(b.size(), true);
        qsizetype start = 0, endA = a.size(), endB = b.size();
        while (start < endA && start < endB && a[start] == b[start]) {
            oldChanged[start] = newChanged[start] = false;
            ++start;
        }
        while (endA > start && endB > start && a[endA - 1] == b[endB - 1]) {
            oldChanged[--endA] = newChanged[--endB] = false;
        }
        // Keep pathological escaped names bounded. Normal components fit in 255 bytes.
        const auto stride = endB - start + 1;
        if (start < endA && start < endB && endA - start <= 65536 / stride) {
            QVector<int> cells((endA - start + 1) * stride);
            const auto length = [&](qsizetype i, qsizetype j) -> int& {
                return cells[(i - start) * stride + j - start];
            };
            for (auto i = endA; i-- > start;)
                for (auto j = endB; j-- > start;)
                    length(i, j) = a[i] == b[j] ? 1 + length(i+1, j+1)
                                                : std::max(length(i+1, j), length(i, j+1));
            auto i = start, j = start;
            while (i < endA && j < endB) {
                if (a[i] == b[j]) {
                    oldChanged[i++] = newChanged[j++] = false;
                } else if (length(i+1, j) >= length(i, j+1)) {
                    ++i;
                } else {
                    ++j;
                }
            }
        }
        const auto add = [&](const QList<QStringView>& parts, const QVector<bool>& changes, int offset) {
            if (offset < 0) return;
            for (qsizetype i = 0; i < parts.size(); ++i) {
                const int size = parts[i].size();
                const bool changed = changes[i];
                if (ext || changed)
                    spans.append({offset, size, ext, changed});
                offset += size;
            }
        };
        add(a, oldChanged, left);
        add(b, newChanged, right);
    }
};
}

void FormatHelper::highlightRename(QObject* target, const QString& before, const QString& after,
                                   const QColor& foreground, bool original) const {
    auto* quick = qobject_cast<QQuickTextDocument*>(target);
    auto* document = quick ? quick->textDocument() : nullptr;
    if (!document)
        return;
    auto* existing = document->findChild<QSyntaxHighlighter*>(QStringLiteral("batchRenameHighlight"));
    auto* highlighter = existing ? static_cast<RenameHighlight*>(existing) : new RenameHighlight(document);
    highlighter->update(before, after, foreground, original);
}

static QString exportRoot()
{
    const auto cache = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    return cache.isEmpty() ? QString() : cache + "/archive-exports";
}

static void reapExports()
{
    const auto root = exportRoot();
    if (root.isEmpty()) return;
    QThreadPool::globalInstance()->start([root] {
        try {
            hics::sweep_offers(rust::Str(root.toStdString()));
        } catch (const std::exception&) {
            qWarning("Archive export cache unavailable");
        }
    });
}

FormatHelper::FormatHelper(QObject* parent)
    : QObject(parent)
{
    auto* sweep = new QTimer(this);
    connect(sweep, &QTimer::timeout, this, reapExports);
    sweep->start(30 * 60 * 1000);
    reapExports();
    m_clock.setSingleShot(true);
    m_clock.setInterval(30000);
    connect(&m_clock, &QTimer::timeout, this, &FormatHelper::clockChanged);
    if (auto* app = qobject_cast<QGuiApplication*>(QCoreApplication::instance())) {
        connect(app, &QGuiApplication::applicationStateChanged, this, [this](Qt::ApplicationState state) {
            if (state == Qt::ApplicationActive) emit clockChanged();
        });
    }
}

namespace {
// Keep Qt's rounding, numeric locale and prefix choice. Qt supplies Latin
// IEC symbols even in ru_RU. Normalize only the terminal unit symbol.
QString localizedSize(const QLocale& locale, qint64 bytes, bool iec)
{
    auto text = locale.formattedDataSize(bytes, 2, iec ? QLocale::DataSizeIecFormat : QLocale::DataSizeSIFormat);
    if (locale.language() != QLocale::Russian) return text;
    const auto suffix = iec ? QStringLiteral("iB") : QStringLiteral("B");
    if (!text.endsWith(suffix) || text.size() < suffix.size() + 2) return text;
    const auto position = text.size() - suffix.size() - 1;
    if (!text.at(position - 1).isSpace()) return text;
    const auto index = (iec ? QStringLiteral("KMGTPE") : QStringLiteral("kMGTPE")).indexOf(text.at(position));
    if (index < 0) return text; // already localized
    text.truncate(position);
    text += (iec ? QStringLiteral("КМГТПЭ") : QStringLiteral("кМГТПЭ")).at(index);
    return text + (iec ? QStringLiteral("иБ") : QStringLiteral("Б"));
}

enum class SizeUnits { Si, Iec, Bytes };
SizeUnits sizeUnits(const QString& preference) {
    const auto value = preference.isEmpty() ? qEnvironmentVariable("HICS_FM_SIZE_UNITS") : preference;
    if (value.compare(QLatin1String("iec"), Qt::CaseInsensitive) == 0) return SizeUnits::Iec;
    if (value.compare(QLatin1String("bytes"), Qt::CaseInsensitive) == 0) return SizeUnits::Bytes;
    return SizeUnits::Si; // Preserve REQ-I18N-012 for missing or unknown preferences.
}
}

QSize FormatHelper::availableSize(QObject* window) const
{
    const auto* client = qobject_cast<QWindow*>(window);
    const auto* screen = client ? client->screen() : nullptr;
    return screen ? screen->availableSize() : QSize{};
}

QString FormatHelper::sizeUnitName() const
{
    switch (sizeUnits(m_sizePreference)) {
    case SizeUnits::Iec: return QStringLiteral("iec");
    case SizeUnits::Bytes: return QStringLiteral("bytes");
    case SizeUnits::Si: return QStringLiteral("si");
    }
    Q_UNREACHABLE();
}

bool FormatHelper::usesExactSizes() const
{
    return sizeUnits(m_sizePreference) == SizeUnits::Bytes;
}

QString FormatHelper::dataSize(qint64 bytes) const
{
    if (bytes < 0)
        return {};
    const auto units = sizeUnits(m_sizePreference);
    const bool iec = units == SizeUnits::Iec;
    // Use a unit symbol below the first prefix. Qt's locale data supplies a fixed
    // plural word here (e.g. Russian "11 байты"), unsuitable for a numeric label.
    if (units == SizeUnits::Bytes || bytes < (iec ? 1024 : 1000))
        return QLocale().toString(bytes) + QChar(0x00a0) + tr("B");
    return localizedSize(QLocale(), bytes, iec);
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
QString qtUnit(const QLocale& locale, qint64 oneUnit, bool iec) {
    const auto example = localizedSize(locale, oneUnit, iec);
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
    const auto units = sizeUnits(m_sizePreference);
    if (units == SizeUnits::Bytes) return exactBytesText(decimal) + QChar(0x00a0) + tr("B");
    const bool iec = units == SizeUnits::Iec;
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
QStringList FormatHelper::spacePair(const QString& required, const QString& available) const
{
    ByteCount need, free;
    if (!parseByteCount(required, need) || !parseByteCount(available, free)) return {};
    const auto exact = [&]() -> QStringList {
        const auto suffix = QChar(0x00a0) + tr("B");
        return {exactBytesText(required) + suffix, exactBytesText(available) + suffix};
    };
    const auto units = sizeUnits(m_sizePreference);
    if (units == SizeUnits::Bytes) return exact();
    const bool iec = units == SizeUnits::Iec;
    const quint64 base = iec ? 1024 : 1000;
    quint64 unit = 1;
    for (int i = 0; i < 6 && std::max(need, free) / unit >= base; ++i) unit *= base;
    if (unit == 1) return exact();
    const QLocale locale;
    const auto suffix = qtUnit(locale, static_cast<qint64>(unit), iec);
    if (suffix.isEmpty()) return exact();
    const auto render = [&](ByteCount bytes) {
        const auto scaled = static_cast<double>(bytes) / static_cast<double>(unit);
        const auto number = bytes && scaled < 0.005
            ? QStringLiteral("<") + locale.toString(0.01, 'f', 2)
            : locale.toString(scaled, 'f', 2);
        return number + QLatin1Char(' ') + suffix;
    };
    const auto a = render(need);
    const auto b = render(free);
    if (a == b && need != free) return exact();
    return {a, b};
}

QString FormatHelper::dataRate(double bytesPerSecond) const
{
    if (!std::isfinite(bytesPerSecond) || bytesPerSecond <= 0) return {};
    const QString size = dataSizeText(QString::number(std::floor(bytesPerSecond), 'f', 0));
    //: %1 is a formatted transfer value. Where present, %2 estimates remaining time.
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

// Limit name comparisons to the local model neighbourhood. Never look up
// paths or modify the display role used for accessibility and file operations.
QString FormatHelper::fileCaption(const QString& name, const QFont& font, qreal width,
                                  const QJSValue& model, int row, int count, const QString& uri, bool twoLines, bool thirdLine) const
{
    if (!(width > 0)) return {};
    const QFontMetricsF metrics(font);
    const auto fits = [&](const QString& text) { return metrics.horizontalAdvance(text) <= width - 1; };
    if (fits(name)) return name;
    const auto bodyOf = [](const QString& text) {
        return text.startsWith(QChar(0x2068)) && text.endsWith(QChar(0x2069))
            ? text.mid(1, text.size()-2) : text;
    };
    const auto body = bodyOf(name);
    QString prefix;
    qsizetype lineStart = 0;
    const auto lines = [&](QString first, QString last) {
        if (body != name) {
            first = QChar(0x2068) + first + QChar(0x2069);
            last = QChar(0x2068) + last + QChar(0x2069);
        }
        return prefix + first + QChar(u'\n') + last;
    };
    // The model strips zero-width joiners. Project the original cluster
    // boundaries onto the safe label without reintroducing hidden controls.
    auto original = body;
    if (uri.contains(QStringLiteral("%E2%80%8D"), Qt::CaseInsensitive) || uri.contains(QChar(0x200d))) {
        const auto leaf = QUrl(uri, QUrl::StrictMode).fileName(QUrl::FullyDecoded);
        if (QString(leaf).remove(QChar(0x200d)) == body) original = leaf;
    }
    QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, original);
    QList<qsizetype> cuts{0};
    qsizetype offset = 0;
    while (finder.toNextBoundary() >= 0) {
        const auto boundary = finder.position();
        const auto cluster = QStringView(original).mid(offset, boundary-offset);
        const auto length = cluster.size() - (original == body ? 0 : cluster.count(QChar(0x200d)));
        if (length) cuts.append(cuts.last() + length);
        offset = boundary;
    }
    qsizetype split = 0;
    if (twoLines) {
        auto high = cuts.size()-1;
        while (split < high) {
            const auto middle = (split+high+1)/2;
            if (fits(body.left(cuts[middle]))) split = middle;
            else high = middle-1;
        }
        if (!split) return elideName(name, font, width);
        if (fits(body.mid(cuts[split]))) return lines(body.left(cuts[split]), body.mid(cuts[split]));
    }

    if (twoLines && thirdLine) {
        const auto start = cuts[split];
        auto high = cuts.size()-1;
        auto next = split;
        while (next < high) {
            const auto middle = (next+high+1)/2;
            if (fits(body.mid(start, cuts[middle]-start))) next = middle;
            else high = middle-1;
        }
        if (next > split) {
            lineStart = start;
            prefix = body.left(start);
            if (body != name) prefix = QChar(0x2068) + prefix + QChar(0x2069);
            prefix += QChar(u'\n');
            split = next;
            if (fits(body.mid(cuts[split])))
                return lines(body.mid(start, cuts[split]-start), body.mid(cuts[split]));
        }
    }

    auto dot = body.lastIndexOf(u'.');
    if (dot > 4 && body.mid(dot-4, 4).compare(QStringLiteral(".tar"), Qt::CaseInsensitive) == 0)
        dot -= 4;
    if (dot <= 0 || !cuts.contains(dot) || !fits(QStringLiteral("…") + body.mid(dot)))
        dot = body.size();
    const auto suffix = body.mid(dot);
    qsizetype common = 0;
    auto* list = qobject_cast<QAbstractItemModel*>(model.toQObject());
    if (list || model.isArray()) {
        for (int i = qMax(0, row-4); i < qMin(count, row+5); ++i) {
            if (i == row) continue;
            const auto other = bodyOf(list ? list->index(i, 0).data(Qt::DisplayRole).toString()
                                           : model.property(i).property("name").toString());
            qsizetype n = 0;
            while (n < dot && n < other.size() && other[n] == body[n]) ++n;
            if (n < dot) common = qMax(common, n);
        }
    }
    const auto end = cuts.indexOf(dot);
    if (end <= 0) return elideName(name, font, width);
    qsizetype first = end - 1;
    if (common && common >= cuts[split])
        while (first && cuts[first] > common) --first;
    qsizetype last = first + 1;
    const auto fragment = [&](qsizetype a, qsizetype b) {
        return QStringLiteral("…") + body.mid(cuts[a], cuts[b]-cuts[a])
            + (b < end ? QStringLiteral("…") : QString()) + suffix;
    };
    if (!twoLines) {
        if (!fits(fragment(first,last))) return elideName(name, font, width);
        // Keep the distinguishing cluster, then share remaining space
        // between a recognisable prefix and context around that cluster.
        qsizetype prefix = 0;
        while (prefix < first && fits(body.left(cuts[prefix+1]) + fragment(first,last))) {
            ++prefix;
            if (first > prefix && fits(body.left(cuts[prefix]) + fragment(first-1,last))) --first;
        }
        const auto text = body.left(cuts[prefix]) + fragment(first,last);
        return body == name ? text : QChar(0x2068) + text + QChar(0x2069);
    }
    if (!fits(fragment(first,last))) return lines(body.mid(lineStart, cuts[split]-lineStart), elideName(body.mid(cuts[split]), font, width));
    while (first > 0 && cuts[first-1] >= lineStart && fits(fragment(first-1,last))) --first;
    while (last < end && fits(fragment(first,last+1))) ++last;
    return lines(body.mid(lineStart, qMin(cuts[split], cuts[first])-lineStart), fragment(first,last));
}

QString FormatHelper::elideName(const QString& name, const QFont& font, qreal width) const
{
    if (!(width > 0)) return {};
    const QFontMetricsF metrics(font);
    if (metrics.horizontalAdvance(name) <= width) return name;
    const bool isolated = name.startsWith(QChar(0x2068)) && name.endsWith(QChar(0x2069));
    const auto body = isolated ? name.mid(1, name.size()-2) : name;
    const auto dot = body.lastIndexOf(u'.');
    QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, body);
    QList<qsizetype> cuts{0};
    while (finder.toNextBoundary() >= 0) cuts.append(finder.position());
    const bool extension = dot > 0 && dot+1 < body.size() && cuts.contains(dot);
    const auto suffix = extension ? body.mid(dot) : QString();
    const auto wrap = [isolated](const QString& text) {
        return isolated ? QChar(0x2068) + text + QChar(0x2069) : text;
    };
    const QString dots = QStringLiteral("…");
    if (metrics.horizontalAdvance(dots + suffix) > width) {
        if (!suffix.isEmpty() && metrics.horizontalAdvance(suffix) <= width) return wrap(suffix);
        return metrics.horizontalAdvance(dots) <= width ? wrap(dots) : QString();
    }
    qsizetype lo = 0, hi = extension ? cuts.indexOf(dot) : cuts.size()-1;
    while (lo < hi) {
        const auto mid = (lo + hi + 1) / 2;
        if (metrics.horizontalAdvance(body.left(cuts[mid]) + dots + suffix) <= width) lo = mid;
        else hi = mid - 1;
    }
    return wrap(body.left(cuts[lo]) + dots + suffix);
}

namespace {
// Derive the month/day order and punctuation from Qt's locale data. Strip year
// and weekday fields with their adjacent literals, retaining East Asian suffixes.
QString monthDayPattern(const QLocale& locale)
{
    const QString pattern = locale.dateFormat(QLocale::LongFormat);
    struct Field { qsizetype begin; qsizetype end; QChar kind; };
    QList<Field> fields;
    bool quoted = false;
    for (qsizetype i = 0; i < pattern.size();) {
        const QChar c = pattern.at(i);
        if (c == QLatin1Char('\'')) {
            if (i + 1 < pattern.size() && pattern.at(i + 1) == c) { i += 2; continue; }
            quoted = !quoted; ++i; continue;
        }
        qsizetype end = i + 1;
        while (end < pattern.size() && pattern.at(end) == c) ++end;
        if (!quoted && (c == QLatin1Char('M') || (c == QLatin1Char('d') && end - i <= 2)))
            fields.append({i, end, c});
        i = end;
    }
    if (fields.size() != 2) return locale.dateFormat(QLocale::ShortFormat);
    qsizetype end = fields.last().end;
    // A trailing day marker (e.g. Japanese 日) belongs to the date, unless
    // followed by another date field such as the year.
    const QString tail = pattern.mid(end);
    const auto nextField = QRegularExpression(QStringLiteral("[ydM]")).match(tail);
    if (!nextField.hasMatch()) end = pattern.size();
    else if (tail.at(nextField.capturedStart()) == QLatin1Char('d'))
        end += nextField.capturedStart(); // e.g. 日 before Japanese weekday
    return pattern.mid(fields.first().begin, end - fields.first().begin);
}
}

qint64 FormatHelper::clockSeconds() const
{
    if (!m_clock.isActive()) m_clock.start();
    return QDateTime::currentSecsSinceEpoch();
}

QString FormatHelper::relativeTime(qint64 timestamp, qint64 now) const
{
    const auto moment = QDateTime::fromSecsSinceEpoch(timestamp).toLocalTime();
    const auto current = now == 0 ? QDateTime::currentDateTime() : QDateTime::fromSecsSinceEpoch(now).toLocalTime();
    if (!moment.isValid() || !current.isValid()) return {};
    const auto locale = m_dateLocale.value_or(QLocale());
    return hics_relative_time(timestamp, current.toSecsSinceEpoch(),
        moment.offsetFromUtc(), current.offsetFromUtc(),
        locale.toString(moment.time(), QLocale::ShortFormat),
        locale.toString(moment.date(), QLocale::ShortFormat),
        locale.toString(moment.date(), monthDayPattern(locale)),
        locale.dayName(moment.date().dayOfWeek(), QLocale::LongFormat));
}

QString FormatHelper::exactTime(qint64 timestamp, quint32 nanoseconds) const
{
    const auto moment = QDateTime::fromSecsSinceEpoch(timestamp).toLocalTime();
    if (!moment.isValid() || nanoseconds >= 1000000000) return {};
    const auto locale = m_dateLocale.value_or(QLocale());
    // LongFormat supplies seconds; fractional digits remain exact, not milliseconds.
    QString fraction;
    if (nanoseconds) {
        QString digits = QString::number(nanoseconds).rightJustified(9, QLatin1Char('0'));
        while (digits.endsWith(QLatin1Char('0'))) digits.chop(1);
        for (auto& digit : digits) digit = QChar(locale.zeroDigit().at(0).unicode() + digit.unicode() - u'0');
        fraction = locale.decimalPoint() + digits;
    }
    const int offset = moment.offsetFromUtc();
    const int absolute = std::abs(offset);
    const auto zone = QStringLiteral("UTC%1%2:%3%4")
        .arg(offset < 0 ? QLatin1String("−") : QLatin1String("+"))
        .arg(absolute / 3600, 2, 10, QLatin1Char('0'))
        .arg((absolute / 60) % 60, 2, 10, QLatin1Char('0'))
        .arg(absolute % 60 ? QStringLiteral(":%1").arg(absolute % 60, 2, 10, QLatin1Char('0')) : QString());
    // Fraction follows the seconds, before AM/PM or zone suffix in the locale pattern.
    QString timePattern = locale.timeFormat(QLocale::LongFormat);
    timePattern.remove(QRegularExpression(QStringLiteral("\\s*t+")));
    const qsizetype seconds = timePattern.indexOf(QLatin1Char('s'));
    if (seconds >= 0 && !fraction.isEmpty()) {
        qsizetype end = seconds;
        while (end < timePattern.size() && timePattern.at(end) == QLatin1Char('s')) ++end;
        timePattern.insert(end, QLatin1Char('\'') + fraction + QLatin1Char('\''));
    }
    return locale.toString(moment.date(), QLocale::LongFormat) + QLatin1Char(' ')
        + locale.toString(moment.time(), timePattern) + QLatin1Char(' ') + zone;
}

namespace {
bool parseSeconds(const QString& text, qint64& seconds)
{
    if (text.isEmpty() || text.size() > 20) return false;
    const qsizetype first = text.startsWith(QLatin1Char('-')) ? 1 : 0;
    if (first == text.size()) return false;
    for (qsizetype i = first; i < text.size(); ++i)
        if (text.at(i) < QLatin1Char('0') || text.at(i) > QLatin1Char('9')) return false;
    bool ok = false;
    seconds = text.toLongLong(&ok);
    return ok;
}
}
QString FormatHelper::exactTimeText(const QString& text, quint32 nanoseconds) const
{
    qint64 seconds;
    if (!parseSeconds(text, seconds) || nanoseconds >= 1000000000) return {};
    if (seconds <= 0 || seconds >= 4133980800LL) return QStringLiteral("—");
    return exactTime(seconds, nanoseconds);
}
QString FormatHelper::relativeTimeText(const QString& text, qint64 now) const
{
    qint64 seconds;
    if (!parseSeconds(text, seconds)) return {};
    if (seconds <= 0 || seconds >= 4133980800LL) return QStringLiteral("—");
    const auto reference = now == 0 ? QDateTime::currentSecsSinceEpoch() : now;
    // File metadata uses absolute dates for clock skew and old files.
    if (seconds > reference || reference - seconds >= 7 * 86400)
        return m_dateLocale.value_or(QLocale()).toString(
            QDateTime::fromSecsSinceEpoch(seconds).toLocalTime().date(), QLocale::ShortFormat);
    return relativeTime(seconds, reference);
}

// Keep directional formatting out of editable values and filesystem operations.
QString FormatHelper::displayName(const QString& value) const
{
    QString clean;
    for (auto c : value) {
        const auto u = c.unicode();
        if ((u >= 0x2066 && u <= 0x2069) || (u >= 0x202a && u <= 0x202e)
            || u == 0x200e || u == 0x200f || u == 0x061c)
            continue;
        clean += c;
    }
    return clean.isEmpty() ? clean : QChar(0x2068) + clean + QChar(0x2069);
}

void FormatHelper::copyPlainPath(const QString& path) const
{
    if (!path.isEmpty()) hics::FilenameClipboardReader::publishText(path);
}

QString FormatHelper::displayLocation(const QString& uri) const
{
    if (uri.isEmpty() || uri.startsWith(u'/')) return displayLiteralPath(uri);
    const QUrl url(uri, QUrl::StrictMode);
    if (!url.isValid() || url.scheme().isEmpty()) return QStringLiteral("…");
    if (uri.startsWith("file:///") && !url.hasQuery() && !url.hasFragment())
        return displayPath(uri);
    if (url.host().isEmpty() && !url.path().startsWith(u'/'))
        return url.scheme() + QStringLiteral(":…");
    return displayLiteralPath(url.toString(QUrl::RemoveUserInfo | QUrl::RemoveQuery
                                          | QUrl::RemoveFragment | QUrl::FullyEncoded));
}

QString FormatHelper::plainLocalPath(const QString& value) const
{
    // Keep clipboard data free of presentation isolates. Never reinterpret
    // remote authorities or invent a name for invalid UTF-8 or unsafe bytes.
    if (value.startsWith("file:///") && !value.startsWith("file:////")) {
        const auto encoded = value.sliced(7);
        static const QRegularExpression unsafe(QStringLiteral(
            R"([?#]|%(?![0-9a-fA-F]{2})|%2[fF]|(?:^|/)(?:\.|%2[eE]){1,2}(?:/|$))"));
        if (!encoded.contains(unsafe)) {
            const auto bytes = QByteArray::fromPercentEncoding(encoded.toUtf8());
            if (bytes.isValidUtf8()) {
                const auto decoded = QString::fromUtf8(bytes);
                static const QRegularExpression controls(QStringLiteral(
                    R"([\p{Cc}\x{061c}\x{200e}\x{200f}\x{2028}-\x{202e}\x{2066}-\x{2069}])"));
                if (!decoded.contains(controls))
                    return decoded;
            }
        }
    }
    return {};
}

QString FormatHelper::displayPath(const QString& value) const
{
    const auto decoded = plainLocalPath(value);
    return displayLiteralPath(decoded.isEmpty() ? value : decoded);
}

QString FormatHelper::displayLiteralPath(const QString& value) const
{
    if (value.isEmpty()) return {};
    auto parts = value.split('/');
    for (auto& part : parts)
        part = displayName(part);
    return QChar(0x2066) + parts.join('/') + QChar(0x2069);
}

QStringList FormatHelper::portableKeys(const QStringList& keys, const QStringList& fallback) const
{
    QStringList result;
    for (const auto& text : keys) {
        const auto key = QKeySequence::fromString(text, QKeySequence::PortableText);
        const auto canonical = key.toString(QKeySequence::PortableText);
        if (key.count() != 1 || canonical.isEmpty() || key[0].key() == Qt::Key_unknown)
            return fallback;
        if (!result.contains(canonical)) result.append(canonical);
    }
    return result;
}

#include <QDrag>
#include <QMimeData>
#include <QPainter>
#include <QUrl>
#include <QWindow>
#include <QDropEvent>

void FormatHelper::prepareExternalMember(const QString& uri, QJSValue ready)
{
    const auto root = exportRoot();
    auto* watcher = new QFutureWatcher<QString>(this);
    connect(watcher, &QFutureWatcher<QString>::finished, this, [watcher, ready]() mutable {
        const auto result = watcher->result();
        watcher->deleteLater();
        if (ready.isCallable()) ready.call({QJSValue(result)});
    });
    watcher->setFuture(QtConcurrent::run([root, uri]() -> QString {
        if (root.isEmpty()) return {};
        try {
            const auto url = hics::external_member(rust::Str(root.toStdString()),
                                                   rust::String(uri.toStdString()));
            return QString::fromUtf8(url.data(), url.size());
        } catch (const std::exception&) {
            return {};
        }
    }));
}

#include <QDesktopServices>

// A URL is never passed to a local operation. Reject credentials, ambiguous
// multi-item offers and mixed lists, and check again at the actual click.
QString FormatHelper::webDrop(const QString& raw) const
{
    if (raw.size() > 8192 || raw.contains(QChar::ReplacementCharacter)) return {};
    QString result;
    for (const auto& line : raw.split('\n')) {
        auto value = line;
        if (value.endsWith('\r')) value.chop(1);
        if (value.isEmpty() || value.startsWith('#')) continue;
        if (!result.isEmpty() || value.contains('\r') || value.contains(QChar::Null)) return {};
        const auto url = QUrl::fromEncoded(value.toUtf8(), QUrl::StrictMode);
        if (!url.isValid() || (url.scheme() != "https" && url.scheme() != "http")
            || url.host().isEmpty() || url.authority().contains('@')) return {};
        result = QString::fromLatin1(url.toEncoded());
    }
    return result;
}

QString FormatHelper::webHost(const QString& raw) const
{
    const auto url = QUrl::fromEncoded(webDrop(raw).toLatin1());
    return url.adjusted(QUrl::RemovePath | QUrl::RemoveQuery | QUrl::RemoveFragment)
        .toString(QUrl::FullyEncoded);
}

bool FormatHelper::openWebDrop(const QString& raw) const
{
    const auto safe = webDrop(raw);
    return !safe.isEmpty() && QDesktopServices::openUrl(QUrl::fromEncoded(safe.toLatin1()));
}

// REQ-INT-123: independent windows run in separate processes. The MIME type
// carries a transient capability, not a path. Avoid reading a foreign offer
// synchronously from the GUI thread or interpreting a tab as a job to copy
// its entire directory. The receiver requests the exact same URI over D-Bus.
#include <QClipboard>
#include "clipboard_intent.h"
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusVirtualObject>
#include <QUuid>
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0) && QT_VERSION < QT_VERSION_CHECK(6, 13, 0)
#include <QtWaylandClient/private/qwaylandwindow_p.h>
#include <QRasterWindow>
#include <QDataStream>
struct xdg_toplevel;
#endif

namespace {
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0) && QT_VERSION < QT_VERSION_CHECK(6, 13, 0)
// Only Qt 6.12's QWaylandDataDevice::startDrag contract has been verified.
// Let Qt own both Wayland objects and the input serial. Never attach the
// source window: its remaining tabs must stay where they were.
class TabPreview final : public QRasterWindow {
public:
    explicit TabPreview(const QPixmap& image) : badge(image) {
        setFlags(Qt::Window | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus
                 | Qt::WindowTransparentForInput);
        auto config = format();
        config.setAlphaBufferSize(8);
        setFormat(config);
        setMinimumSize(badge.deviceIndependentSize().toSize());
        setMaximumSize(minimumSize());
        resize(minimumSize());
    }
private:
    void paintEvent(QPaintEvent*) override {
        QPainter painter(this);
        painter.setCompositionMode(QPainter::CompositionMode_Source);
        painter.drawPixmap(0, 0, badge);
    }
    QPixmap badge;
};

class TabDragMime final : public QMimeData {
public:
    explicit TabDragMime(QWindow* preview) : window(preview) {}
    // QWaylandDataSource only advertises formats(). Never put a pointer
    // into the actual offer, even temporarily. Qt reads it synchronously
    // once before start_drag and before any receiver can request bytes.
    bool hasFormat(const QString& type) const override {
        return (window && type == windowType) || QMimeData::hasFormat(type);
    }
protected:
    QVariant retrieveData(const QString& type, QMetaType requested) const override {
        QByteArray bytes;
        if (type == windowType && window) {
            QDataStream stream(&bytes, QIODevice::WriteOnly);
            stream << reinterpret_cast<qintptr>(window.data());
            window.clear();
        } else if (type == positionType) {
            QDataStream stream(&bytes, QIODevice::WriteOnly);
            stream << QPoint(-8, -8);
        } else {
            return QMimeData::retrieveData(type, requested);
        }
        return bytes;
    }
private:
    mutable QPointer<QWindow> window;
    const QString windowType = QStringLiteral("application/x-qt-mainwindowdrag-window");
    const QString positionType = QStringLiteral("application/x-qt-mainwindowdrag-position");
};
#endif
const auto tabPrefix = QStringLiteral("application/x-hics-tab-v1-");
const auto tabInterface = QStringLiteral("org.hics.Files.Tab");
const auto tabPath = QStringLiteral("/org/hics/Files/Tab/");

bool tabUri(const QString& uri) {
    if (uri.isEmpty() || uri.size() > 16384) return false;
    const auto url = QUrl::fromEncoded(uri.toUtf8(), QUrl::StrictMode);
    return url.isLocalFile() && url.authority().isEmpty() && url.path().startsWith('/')
        && !url.hasFragment() && !url.hasQuery() && !url.path().contains(QChar::Null);
}

class TabOffer final : public QDBusVirtualObject {
public:
    explicit TabOffer(QObject* parent, const QString& uri)
        : QDBusVirtualObject(parent), location(uri) {}
    bool pending() const { return !location.isEmpty(); }
    QString introspect(const QString&) const override { return {}; }
    bool handleMessage(const QDBusMessage& request, const QDBusConnection& bus) override {
        if (request.interface() != tabInterface || request.member() != QStringLiteral("Read")
            || !request.arguments().isEmpty() || location.isEmpty()) return false;
        const QString url = std::exchange(location, QString{});
        return bus.send(request.createReply(QVariant(url)));
    }
private:
    QString location;
};

TabOffer* offerTab(QObject* parent, const QString& uri, QString& format)
{
    auto bus = QDBusConnection::sessionBus();
    const auto unique = bus.baseService();
    if (!bus.isConnected() || !unique.startsWith(QStringLiteral(":1."))) return nullptr;
    const auto token = QUuid::createUuid().toString(QUuid::Id128);
    auto* offer = new TabOffer(parent, uri);
    if (!bus.registerVirtualObject(tabPath + token, offer)) {
        delete offer;
        return nullptr;
    }
    format = tabPrefix + unique.mid(3) + '-' + token;
    return offer;
}
}

bool FormatHelper::copyTab(QObject* owner, const QString& uri)
{
    auto* window = qobject_cast<QWindow*>(owner);
    if (!window || window != QGuiApplication::focusWindow() || !tabUri(uri)
        || !window->property("canReceiveTab").toBool()) return false;
    QString format;
    auto data = std::make_unique<QMimeData>();
    // Losing the clipboard destroys the offer. History cannot replay its URI.
    auto* offer = offerTab(data.get(), uri, format);
    if (!offer) return false;
    QTimer::singleShot(120000, Qt::PreciseTimer, offer, &QObject::deleteLater);
    data->setData(format, QByteArrayLiteral("1"));
    auto& tracker = hics::ClipboardIntentTracker::instance();
    const auto ticket = tracker.begin();
    if (!ticket) return false;
    const auto receipt = tracker.latest();
    tracker.publish(ticket, data.release());
    return tracker.ownsPublished(receipt);
}

bool FormatHelper::pasteTab(QObject* owner)
{
    if (!owner || owner != QGuiApplication::focusWindow()) return false;
    const auto* data = QGuiApplication::clipboard()->mimeData();
    if (!data) return false;
    // Only inspect advertised types. Never request data from a foreign GUI.
    for (const auto& format : data->formats())
        if (format.startsWith(tabPrefix)) return receiveTab(owner, format, true);
    return false;
}

bool FormatHelper::dragTab(QObject* owner, const QString& uri, const QColor& surface, const QColor& ink)
{
    auto* window = qobject_cast<QWindow*>(owner);
    if (!window || window != QGuiApplication::focusWindow() || !tabUri(uri)) return false;
    QString format;
    QPointer<TabOffer> offer = offerTab(this, uri, format);
    if (!offer) return false;
    auto* drag = new QDrag(window);
    QPixmap badge(QSize(116, 40) * window->devicePixelRatio());
    badge.setDevicePixelRatio(window->devicePixelRatio());
    badge.fill(Qt::transparent);
    QPainter painter(&badge);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(surface);
    painter.drawRoundedRect(QRectF(0,0,116,40),20,20);
    painter.setPen(ink);
    const auto name = QUrl(uri).fileName();
    painter.drawText(QRectF(8,0,100,40), Qt::AlignCenter,
                     painter.fontMetrics().elidedText(name.isEmpty() ? QStringLiteral("/") : name,
                                                      Qt::ElideMiddle, 100));
    painter.end();
    QMimeData* mime = nullptr;
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0) && QT_VERSION < QT_VERSION_CHECK(6, 13, 0)
    std::unique_ptr<TabPreview> preview;
    auto* platform = dynamic_cast<QtWaylandClient::QWaylandWindow*>(window->handle());
    if (platform && platform->display()->xdgToplevelDragManager()) {
        preview = std::make_unique<TabPreview>(badge);
        preview->setScreen(window->screen());
        preview->show();
        auto* native = dynamic_cast<QtWaylandClient::QWaylandWindow*>(preview->handle());
        if (native && native->surfaceRole<xdg_toplevel>()) {
            mime = new TabDragMime(preview.get());
            QPixmap transparent(1, 1);
            transparent.fill(Qt::transparent);
            drag->setPixmap(transparent);
        } else {
            preview.reset();
        }
    }
#endif
    const bool nativeDrag = mime != nullptr;
    if (!mime) {
        mime = new QMimeData;
        drag->setPixmap(badge);
    }
    mime->setData(format, uri.toUtf8() + "\r\n");
    drag->setMimeData(mime);
    drag->setHotSpot(QPoint(-8,-8));
    const QPointer<QWindow> origin(window);
    const auto result = drag->exec(Qt::CopyAction, Qt::CopyAction);
    if (offer) {
        if (result == Qt::IgnoreAction) offer->deleteLater();
        else QTimer::singleShot(5000, offer.data(), [this, offer, origin] {
            // A drop can precede the target's asynchronous D-Bus read.
            // Use the existing invalid-drop notice if nobody read the URI.
            offer->deleteLater();
            if (origin && offer->pending()) emit tabDropped(origin.data(), QString{});
        });
    }
    // Qt reports MoveAction for a performed toplevel drop, including a
    // drop outside a dock target. The original tab is always retained.
    return result == Qt::CopyAction || (nativeDrag && result == Qt::MoveAction);
}

bool FormatHelper::dragFiles(const QStringList& entries, const QColor& surface, const QColor& ink)
{
    auto* window = QGuiApplication::focusWindow();
    if (!window || entries.isEmpty() || entries.size() > 10000) return false;
    using Lease = std::shared_ptr<rust::Box<hics::ArchiveOffer>>;
    Lease lease;
    QStringList local = entries;
    if (entries.first().startsWith("archive://")) {
        const auto root = exportRoot();
        if (root.isEmpty()) return false;
        QPointer<QWindow> origin(window);
        QFutureWatcher<Lease> watcher;
        QEventLoop loop;
        connect(&watcher, &QFutureWatcher<Lease>::finished, &loop, &QEventLoop::quit);
        watcher.setFuture(QtConcurrent::run([root, entries]() -> Lease {
            try {
                rust::Vec<rust::String> members;
                qsizetype size = 0;
                for (const auto& entry : entries) {
                    const auto bytes = entry.toUtf8();
                    size += bytes.size() + 2;
                    if (size > 4 * 1024 * 1024) return {};
                    members.push_back(rust::String(bytes.toStdString()));
                }
                return std::make_shared<rust::Box<hics::ArchiveOffer>>(
                    hics::prepare_offer(rust::Str(root.toStdString()), std::move(members)));
            } catch (const std::exception&) {
                return {};
            }
        }));
        // Keep processing paint and release events while the worker verifies the members.
        if (!watcher.isFinished()) loop.exec();
        if (!watcher.isFinished() || !origin || QGuiApplication::focusWindow() != origin
            || !(QGuiApplication::mouseButtons() & Qt::LeftButton)) return false;
        lease = watcher.result();
        if (!lease) return false;
        local.clear();
        for (const auto& url : hics::offer_urls(**lease))
            local.append(QString::fromUtf8(url.data(), url.size()));
    }
    QList<QUrl> urls;
    qsizetype bytes = 0;
    for (const auto& entry : local) {
        const auto encoded = entry.toUtf8();
        bytes += encoded.size() + 2;
        if (bytes > 4 * 1024 * 1024) return false;
        const auto url = QUrl::fromEncoded(encoded, QUrl::StrictMode);
        if (!url.isValid() || !url.isLocalFile() || !url.authority().isEmpty()
            || url.hasQuery() || url.hasFragment() || !url.path().startsWith('/')) return false;
        urls.append(url);
    }
    // QDrag owns the MIME data. Neither a nested event loop nor the target can
    // cause a source deletion: only Copy is offered, independent of clipboard state.
    auto* drag = new QDrag(window);
    auto* data = new QMimeData;
    data->setUrls(urls);
    // The local asynchronous drop queue cannot retain a session-scoped URI.
    if (lease) data->setData("application/x-hics-archive-lease", "1");
    drag->setMimeData(data);
    const auto scale = window->devicePixelRatio();
    QPixmap badge(QSize(88, 40) * scale);
    badge.setDevicePixelRatio(scale);
    badge.fill(Qt::transparent);
    QPainter painter(&badge);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(surface);
    painter.drawRoundedRect(QRectF(0,0,88,40),20,20);
    painter.setPen(ink);
    auto font = painter.font();
    font.setPixelSize(16);
    font.setBold(true);
    painter.setFont(font);
    painter.drawText(QRectF(0,0,88,40), Qt::AlignCenter, QLocale().toString(entries.size()));
    painter.end();
    drag->setPixmap(badge);
    drag->setHotSpot(QPoint(-8,-8));
    drag->exec(Qt::CopyAction, Qt::CopyAction);
    return true;
}

// QQuickDragEvent exposes proposedAction but not the actual keyboard
// modifiers. Observe the delivered event, without consuming it or polling.
#include <QInputDevice>

bool FormatHelper::touchScreen() const
{
    if (m_touchSeen) return true;
    for (const auto* device : QInputDevice::devices())
        if (device->type() == QInputDevice::DeviceType::TouchScreen) return true;
    return false;
}

void FormatHelper::observeDragWindow(QObject* window)
{
    if (auto* surface = qobject_cast<QWindow*>(window)) surface->installEventFilter(this);
}

bool FormatHelper::receiveTab(QObject* owner, const QString& format, bool commit)
{
    static const QRegularExpression token(QStringLiteral("^([0-9]{1,10})-([a-f0-9]{32})$"));
    if (m_receivingTab || format.size() > tabPrefix.size() + 43
        || !owner->property("canReceiveTab").toBool()) return false;
    const auto match = token.match(format.mid(tabPrefix.size()));
    if (!match.hasMatch()) return false;
    auto bus = QDBusConnection::sessionBus();
    const auto service = QStringLiteral(":1.") + match.captured(1);
    if (!bus.isConnected() || service == bus.baseService()) return false;
    if (!commit) return true;
    m_receivingTab = true;
    m_dragModifiers = 0;
    const auto call = QDBusMessage::createMethodCall(service, tabPath + match.captured(2),
                                                      tabInterface, QStringLiteral("Read"));
    auto* pending = new QDBusPendingCallWatcher(bus.asyncCall(call, 3000), this);
    connect(pending, &QDBusPendingCallWatcher::finished, this,
            [this, target=QPointer<QObject>(owner)](QDBusPendingCallWatcher* watcher) {
        m_receivingTab = false;
        QDBusPendingReply<QString> reply = *watcher;
        watcher->deleteLater();
        if (target && target->property("canReceiveTab").toBool())
            emit tabDropped(target.data(), !reply.isError() && tabUri(reply.value())
                            ? reply.value() : QString{});
    });
    return true;
}

bool FormatHelper::eventFilter(QObject* owner, QEvent* event)
{
    switch (event->type()) {
    case QEvent::TouchEnd:
        // Do not move the pressed target under a finger on a hot-plugged display.
        if (!m_touchSeen) {
            m_touchSeen = true;
            QMetaObject::invokeMethod(this, [this] { emit touchScreenChanged(); }, Qt::QueuedConnection);
        }
        break;
    case QEvent::DragEnter:
    case QEvent::DragMove:
    case QEvent::Drop: {
        auto* drop = static_cast<QDropEvent*>(event);
        m_dragModifiers = drop->modifiers().toInt();
        if (!drop->mimeData()) break;
        for (const auto& format : drop->mimeData()->formats()) {
            if (!format.startsWith(tabPrefix)) continue;
            drop->ignore();
            // Always consume a tab marker. Even a malformed or stale one
            // must never reach the ordinary folder or Trash drop handler.
            if (!drop->possibleActions().testFlag(Qt::CopyAction)
                || !receiveTab(owner, format, event->type() == QEvent::Drop)) return true;
            drop->setDropAction(Qt::CopyAction);
            drop->accept();
            return true;
        }
        break;
    }
    case QEvent::DragLeave:
        m_dragModifiers = 0;
        break;
    default:
        break;
    }
    return false;
}

#include <QBuffer>
#include <QPdfWriter>
#include <QProcess>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

QString FormatHelper::chord(int key, int modifiers) const {
    if (key == Qt::Key_unknown || key == Qt::Key_Shift || key == Qt::Key_Control ||
        key == Qt::Key_Alt || key == Qt::Key_Meta || key == Qt::Key_AltGr) return {};
    return QKeySequence(QKeyCombination(Qt::KeyboardModifiers(modifiers), Qt::Key(key)))
        .toString(QKeySequence::PortableText);
}

// Snapshot just the key names. Commands returned by the compositor stay private.
void FormatHelper::checkDesktopKeys(const QVariantList& rows) {
    if (qEnvironmentVariableIsEmpty("HYPRLAND_INSTANCE_SIGNATURE") || (qEnvironmentVariableIsSet("HICS_FM_SMOKE_OUTPUT") && !qEnvironmentVariableIsSet("HICS_FM_TEST_BIND_SOCKET"))) return;
    auto* query = new QProcess(this);
    query->setStandardErrorFile(QProcess::nullDevice());
    connect(query, &QProcess::errorOccurred, query, [query](QProcess::ProcessError error){
        if (error == QProcess::FailedToStart) query->deleteLater();
    });
    connect(query, &QProcess::readyReadStandardOutput, query, [query]{
        if (query->bytesAvailable() > 4194304) query->kill();
    });
    connect(query, &QProcess::finished, query, [query,rows](int code,QProcess::ExitStatus status){
        query->deleteLater();
        if (code || status != QProcess::NormalExit || query->bytesAvailable() > 4194304) return;
        const auto bindings = QJsonDocument::fromJson(query->readAllStandardOutput()).array();
        for (const auto& value : bindings) {
            const auto binding = value.toObject();
            if (!binding["submap"].toString().isEmpty()) continue;
            const auto mask = binding["modmask"].toInt();
            QString key;
            if (mask & 64) key += "Meta+";
            if (mask & 4) key += "Ctrl+";
            if (mask & 8) key += "Alt+";
            if (mask & 1) key += "Shift+";
            key += binding["key"].toString();
            const auto combo = QKeySequence::fromString(key);
            if (combo.isEmpty() || combo[0].key()==Qt::Key_unknown) continue;
            for (const auto& row : rows) {
                const auto map = row.toMap();
                for (const auto& seq : map["keys"].toStringList())
                    if (combo == QKeySequence::fromString(seq))
                        qInfo() << "Desktop shortcut conflict" << map["code"].toString() << seq;
            }
        }
    });
    QTimer::singleShot(1500,query,[query]{ if (query->state()!=QProcess::NotRunning) query->kill(); });
    query->start("/usr/bin/hyprctl",{"-j","binds"});
}

// Render into memory. Only the preferences worker publishes the finished PDF.
QString FormatHelper::shortcutSheet(const QVariantList& rows) const {
    QByteArray bytes;
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::WriteOnly)) return {};
    {
        QPdfWriter pdf(&buffer);
        pdf.setPageSize(QPageSize(QPageSize::A4));
        pdf.setResolution(144);
        QPainter painter(&pdf);
        if (!painter.isActive()) return {};
        const int half = pdf.width()/2;
        // A4 at 144 dpi. Keep each action together and never shrink below 9 pt.
        for (int points = 10; points >= 9; --points) {
            auto font = painter.font();
            font.setPointSize(points);
            painter.setFont(font);
            const QFontMetrics metrics(font, &pdf);
            const int step = metrics.height() + 1;
            const int width = half - 24;
            QList<QPair<QRect,QString>> lines;
            int column = 0, y = 0;
            for (const auto &row : rows) {
                const auto map = row.toMap();
                const auto keys = map["keys"].toStringList();
                if (keys.isEmpty()) continue;
                QStringList group;
                QString line;
                const auto append = [&](const QString& token) {
                    const auto candidate = line.isEmpty() ? token : line + "  " + token;
                    if (!line.isEmpty() && metrics.horizontalAdvance(candidate) > width) {
                        group.append(line);
                        line = token;
                    } else {
                        line = candidate;
                    }
                };
                const auto title = map["title"].toString();
                if (metrics.horizontalAdvance(title) <= width) {
                    append(title);
                } else {
                    for (const auto& word : title.split(' ', Qt::SkipEmptyParts)) append(word);
                }
                for (const auto& key : keys) append(key);
                group.append(line);
                const auto height = step * group.size();
                if (y + height > pdf.height()) {
                    ++column;
                    y = 0;
                }
                if (column > 1 || height > pdf.height()) {
                    column = 2;
                    break;
                }
                for (const auto& text : group) {
                    if (metrics.horizontalAdvance(text) > width) {
                        column = 2;
                        break;
                    }
                    lines.append({QRect(column * half + 6, y, half - 12, step), text});
                    y += step;
                }
                if (column > 1) break;
            }
            if (column > 1 || lines.isEmpty()) {
                if (points == 9) return {};
                continue;
            }
            for (const auto& line : lines)
                painter.drawText(line.first, Qt::AlignLeft|Qt::AlignVCenter|Qt::TextSingleLine,line.second);
            break;
        }
        if (!painter.end()) return {};
    }
    return QString::fromLatin1(bytes.toHex());
}
#include "window_index.inc"

#include <QDBusMetaType>
#include <QProcess>
#include <QRegularExpression>

void FormatHelper::shareDevices(QJSValue ready)
{
    using Names = QMap<QString, QString>;
    qDBusRegisterMetaType<Names>();
    auto message = QDBusMessage::createMethodCall("org.kde.kdeconnect", "/modules/kdeconnect",
                                                 "org.kde.kdeconnect.daemon", "deviceNames");
    message.setAutoStartService(false);
    message << true << true; // reachable and paired only
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message, 3000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [watcher, ready]() mutable {
        const QDBusPendingReply<Names> reply = *watcher;
        watcher->deleteLater();
        QJsonArray rows;
        if (!reply.isError()) {
            const auto names = reply.value();
            for (auto it = names.cbegin(); it != names.cend() && rows.size() < 64; ++it)
                rows.append(QJsonObject{{"key", it.key()}, {"name", it.value().left(100)}});
        }
        if (ready.isCallable()) ready.call({QString::fromUtf8(QJsonDocument(rows).toJson(QJsonDocument::Compact))});
    });
}

void FormatHelper::shareDevice(const QString& device, const QString& uri, QJSValue ready)
{
    static const QRegularExpression identifier(QStringLiteral(R"(^[a-zA-Z0-9_-]{1,128}\z)"));
    const auto url = QUrl::fromEncoded(uri.toUtf8(), QUrl::StrictMode);
    if (!identifier.match(device).hasMatch() || !url.isLocalFile() || !url.host().isEmpty()
        || !url.path().startsWith('/') || url.hasQuery() || url.hasFragment()) {
        ready.call({false});
        return;
    }
    auto *job = new QProcess(this);
    auto *deadline = new QTimer(job);
    deadline->setSingleShot(true);
    connect(deadline, &QTimer::timeout, job, &QProcess::kill);
    auto done = [job, ready](bool ok) mutable {
        job->deleteLater();
        if (ready.isCallable()) ready.call({ok});
    };
    connect(job, &QProcess::finished, job, [done](int code, QProcess::ExitStatus status) mutable {
        done(status == QProcess::NormalExit && code == 0);
    });
    connect(job, &QProcess::errorOccurred, job, [done](QProcess::ProcessError error) mutable {
        if (error == QProcess::FailedToStart) done(false);
    });
    job->setStandardOutputFile(QProcess::nullDevice());
    job->setStandardErrorFile(QProcess::nullDevice());
    job->start("/usr/bin/kdeconnect-cli", {"--device", device, "--share", url.toString(QUrl::FullyEncoded)}, QIODevice::ReadOnly);
    deadline->start(15000);
}

void FormatHelper::stopInspector()
{
    auto* job = m_inspector;
    m_inspector = nullptr;
    if (job) job->kill();
}

void FormatHelper::inspectRepository(const QString& uri, const QString& key, QJSValue ready)
{
    stopInspector();
    const auto url = QUrl::fromEncoded(uri.toUtf8(), QUrl::StrictMode);
    if (!url.isLocalFile() || !url.host().isEmpty() || !url.path().startsWith('/')
        || url.hasQuery() || url.hasFragment() || url.path().contains(QChar::Null)
        || url.path().contains(QChar::ReplacementCharacter) || key.size() > 8192) {
        ready.call({QStringLiteral(R"({"error":"local"})")});
        return;
    }
    auto* job = new QProcess(this);
    m_inspector = job;
    auto* timer = new QTimer(job);
    timer->setSingleShot(true);
    connect(timer, &QTimer::timeout, job, &QProcess::kill);
    auto finish = [this,job,ready](bool ok) mutable {
        job->deleteLater();
        if (m_inspector != job) return;
        m_inspector = nullptr;
        const auto data = ok ? job->readAllStandardOutput() : QByteArray();
        if (ready.isCallable()) ready.call({QString::fromUtf8(data)});
    };
    connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) mutable {
        finish(code == 0 && status == QProcess::NormalExit);
    });
    connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) mutable {
        if (error == QProcess::FailedToStart) finish(false);
    });
    job->setStandardErrorFile(QProcess::nullDevice());
    job->start(QCoreApplication::applicationDirPath() + "/hics-fm-git", {url.toLocalFile(),key}, QIODevice::ReadOnly);
    timer->start(12000);
}
