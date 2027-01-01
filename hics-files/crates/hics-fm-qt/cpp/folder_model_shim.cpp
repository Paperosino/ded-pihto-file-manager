#include "folder_model_shim.h"
#include "clipboard_intent.h"
#include <QPointer>
#ifdef HICS_MODEL_TESTER
#include <QtTest/QAbstractItemModelTester>
#endif
#include "hics-fm-qt/src/model.cxxqt.h"
#include "hics-fm-qt/src/clipboard.cxx.h"
#include <QMimeData>
#include <QMimeDatabase>
#include <QMimeType>
#include <QCoreApplication>
#include <QThread>
#include <QCollator>
#include <QGuiApplication>
#include <QClipboard>
#include <QUrl>
#include <QtConcurrent/QtConcurrentRun>
#include <QVariant>
#include <limits>
#include <string_view>
#include <algorithm>
#include <array>

namespace hics {
namespace {
// The immutable Rust slice lives throughout one projection call. Keep only the
// last value per low-cardinality field. Names and URIs are never interned.
class RepeatedText {
    std::string_view previous;
    QString decoded;
public:
    QString operator()(const ::rust::String& value) {
        return decode({value.data(), value.size()});
    }
    QString decode(std::string_view bytes) {
        if (previous != bytes) {
            decoded = QString::fromUtf8(bytes.data(), static_cast<qsizetype>(bytes.size()));
            previous = bytes;
        }
        return decoded;
    }
};

// A Rust String is valid UTF-8. Only an exact ASCII leaf can be restored
// from Latin-1 without decoding the two full strings on the GUI thread.
constexpr std::string_view compactLeaf(std::string_view name, std::string_view uri, size_t limit) {
    constexpr std::string_view fsi = "\xe2\x81\xa8", pdi = "\xe2\x81\xa9";
    if (name.size() <= fsi.size() + pdi.size() || name.size() > limit + fsi.size() + pdi.size()
        || name.substr(0, fsi.size()) != fsi
        || name.substr(name.size() - pdi.size()) != pdi) return {};
    name.remove_prefix(fsi.size());
    name.remove_suffix(pdi.size());
    if (uri.size() <= name.size() || uri[uri.size() - name.size() - 1] != '/'
        || uri.substr(uri.size() - name.size()) != name) return {};
    for (unsigned char ch : name)
        if (ch >= 128 || ch == '/') return {};
    return name;
}

static_assert(compactLeaf("abcx\u2069", "file:///x", 1).empty());
static_assert(compactLeaf("\u2068xabc", "file:///x", 1).empty());
static_assert(compactLeaf("\u2068x\u2069", "file:///y", 1).empty());
static_assert(compactLeaf("\u2068z10.txt\u2069", "file:///a/z10.txt", 7) == "z10.txt");
static_assert(compactLeaf("\u2068z10.txt\u2069", "file:///a/z10.txt", 6).empty());
static_assert(compactLeaf("\u2068x\u2069", "file:///ax", 1).empty());
static_assert(compactLeaf("\u2068a/b\u2069", "file:///a/b", 3).empty());
static_assert(compactLeaf("\u2068я\u2069", "file:///я", 15).empty());
static_assert(compactLeaf("\u2068a b\u2069", "file:///a%20b", 15).empty());
} // namespace

// PERF: scripts/compare-view-memory.py. Each publication owns a tiny ring,
// so alternating MIME types can share a description without retaining a
// global pool across directories, locales or icon theme changes.
struct FolderModelShim::BatchText {
    RepeatedText kind, mime, icon, badge, type, directory;
    std::array<std::shared_ptr<const Description>, 8> recent{};
    size_t cursor = 0;

    static QString text(const ::rust::String& value) {
        return QString::fromUtf8(value.data(), static_cast<qsizetype>(value.size()));
    }

    std::shared_ptr<const Description> describe(const UiRow& row, QString prefix) {
        Description candidate{kind(row.kind_id), mime(row.mime), icon(row.icon),
                              badge(row.link_badge), type(row.type_description), text(row.name_hex), std::move(prefix)};
        for (const auto& saved : recent)
            if (saved && *saved == candidate) return saved;
        auto& next = recent[cursor++ % recent.size()];
        next = std::make_shared<const Description>(std::move(candidate));
        return next;
    }

    CachedRow project(const UiRow& row) {
        CachedRow::Label label;
        QString prefix;
        CachedRow::Leaf leaf;
        const std::string_view uri(row.uri.data(), row.uri.size());
        const auto bytes = row.name_hex.size() == 0
            ? compactLeaf({row.name.data(), row.name.size()}, uri, leaf.bytes.size())
            : std::string_view{};
        if (!bytes.empty()) {
            leaf.size = static_cast<quint8>(bytes.size());
            std::copy_n(bytes.data(), leaf.size, leaf.bytes.begin());
            label = leaf;
            prefix = directory.decode(uri.substr(0, uri.size() - bytes.size()));
        } else {
            label = std::make_shared<const CachedRow::Literal>(
                CachedRow::Literal{text(row.name), text(row.uri)});
        }
        return {std::move(label), describe(row, std::move(prefix)),
                row.id, row.size, row.modified, row.allocated, row.modified_nsec,
                row.directory, row.modified_available, false, row.execute_bits};
    }
};

static void requireGuiThread(const QObject* owner) {
    if (!QThread::isMainThread() || owner->thread() != QThread::currentThread())
        qFatal("FolderModelShim publication outside the GUI thread");
}
int32_t compare_local_names(::rust::Str left, ::rust::Str right) {
    // The GUI language/locale is installed once at startup. A collator is reentrant,
    // so each sorting worker keeps its own instance.
    thread_local const auto collator = [] {
        // LANGUAGE is a list of message catalogs. A missing first catalog
        // must not force C collation for an independently selected LC_COLLATE.
        auto category = qEnvironmentVariable("LC_ALL");
        if (category.isEmpty()) category = qEnvironmentVariable("LC_COLLATE");
        if (category.isEmpty()) category = qEnvironmentVariable("LANG");
        const auto locale = category.isEmpty() ? QLocale() : QLocale(category);
        // Literal C/POSIX uses the Rust byte comparator. C.UTF-8 and
        // unknown categories still need numeric ordering for the name view.
        QCollator value{locale.language() == QLocale::C ? QLocale(QLocale::English) : locale};
        value.setNumericMode(true);
        return value;
    }();
    return collator.compare(QString::fromUtf8(left.data(), qsizetype(left.size())),
                            QString::fromUtf8(right.data(), qsizetype(right.size())));
}

QString mime_theme_key(const QString& mime) {
    if (QThread::isMainThread() || mime.isEmpty()) return {};
    const auto type = QMimeDatabase().mimeTypeForName(mime);
    if (!type.isValid()) return {};
    return type.genericIconName();
}

QString hics_mime_description(const QString& mime) {
    // Even a name lookup may initialize/check the on-disk shared MIME database.
    // Refuse UI calls before constructing the database (including release builds).
    const auto* app = QCoreApplication::instance();
    if ((app && QThread::currentThread() == app->thread()) || mime.isEmpty()) return {};
    const auto type = QMimeDatabase().mimeTypeForName(mime);
    if (!type.isValid()) return {};
    const auto description = type.comment();
    return description == mime || description == type.name() ? QString{} : description;
}

// REQ-UX-003: reserve 25 ms for layout and presentation before the 200 ms deadline.
// Use the original request time, including directory resolution before listingActive.
void FolderModelShim::arm_listing_feedback(int32_t elapsedMs) {
    constexpr int revealMs = 175;
    stop_listing_feedback();
    m_listingDelay.start(revealMs - std::clamp<int>(elapsedMs, 0, revealMs));
}

void FolderModelShim::stop_listing_feedback() {
    m_listingDelay.stop();
    if (std::exchange(m_listingFeedbackDue, false))
        emit listingFeedbackDueChanged();
}

FolderModelShim::FolderModelShim(QObject* parent) : QAbstractListModel(parent) {
    m_listingDelay.setSingleShot(true);
    m_listingDelay.setTimerType(Qt::PreciseTimer);
    connect(&m_listingDelay, &QTimer::timeout, this, [this] {
        m_listingFeedbackDue = true;
        emit listingFeedbackDueChanged();
    });
#ifdef HICS_MODEL_TESTER
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_OUTPUT")) {
        new QAbstractItemModelTester(this, QAbstractItemModelTester::FailureReportingMode::Fatal, this);
        static const bool announced = [] { qInfo("PASS attached Fatal model tester"); return true; }();
        Q_UNUSED(announced);
    }
#endif
    (void)ClipboardIntentTracker::instance();
    auto stale = [this] {
        if (!m_pendingClipboard && m_clipboardError.isEmpty())
            m_clipboardError = tr("Clipboard preparation was cancelled because the clipboard changed or another copy started.");
    };
    connect(&m_clipboard, &QFutureWatcher<QString>::finished, this, [this, stale] {
        auto completed = m_clipboard.future();
        const auto text = completed.takeResult();
        if (!ClipboardIntentTracker::instance().current(m_clipboardTicket)) stale();
        else if (text.isNull()) m_clipboardError = tr("The selection is too large to copy as text (4 MiB limit).");
        else {
            auto* mime = new QMimeData();mime->setText(text);
            QPointer<FolderModelShim> guard(this);
            ClipboardIntentTracker::instance().publish(m_clipboardTicket,mime);
            if (!guard) return;
        }
        if (!m_clipboardError.isEmpty()) ClipboardIntentTracker::instance().fail(m_clipboardTicket);
        finishClipboard();
    });
    connect(&m_fileClipboard, &QFutureWatcher<FilePayload>::finished, this, [this, stale] {
        auto completed = m_fileClipboard.future();
        auto payload = completed.takeResult();
        auto& tracker = ClipboardIntentTracker::instance();
        const auto receipt = tracker.latest();
        if (!ClipboardIntentTracker::instance().current(m_clipboardTicket)) stale();
        else if (!payload.error.isEmpty()) m_clipboardError = payload.error;
        else if (!payload.pages.isEmpty()) {
            QPointer<FolderModelShim> guard(this);
            ClipboardIntentTracker::instance().publish(m_clipboardTicket,
                new DeferredFiles(std::move(payload.pages), payload.kde == "1"));
            if (!guard) return;
        }
        else {
            auto* mime = new QMimeData();
            mime->setData(QStringLiteral("text/uri-list"), payload.uriList);
            mime->setData(QStringLiteral("x-special/gnome-copied-files"), payload.gnome);
            mime->setData(QStringLiteral("application/x-kde-cutselection"), payload.kde);
            mime->setText(payload.text);
            QPointer<FolderModelShim> guard(this);
            ClipboardIntentTracker::instance().publish(m_clipboardTicket,mime);
            if (!guard) return;
        }
        if (!m_clipboardError.isEmpty()) tracker.fail(m_clipboardTicket);
        else if (m_clipboardCopyCount > 0 && receipt && receipt->ticket == m_clipboardTicket
                 && tracker.ownsPublished(receipt)) {
            QPointer<FolderModelShim> guard(this);
            emit filesCopiedToClipboard(m_clipboardCopyCount);
            if (!guard) return;
        }
        finishClipboard();
    });
}
FolderModelShim::~FolderModelShim() {
    auto& tracker = ClipboardIntentTracker::instance();
    auto cancelPreparing = [&tracker](quint64 ticket) {
        const auto intent = tracker.latest();
        // The eager published MIME belongs to the application, not this projection.
        // During setMimeData the generation already advances, but the receipt remains
        // Preparing until publication returns; deletion there still cancels the job.
        if (intent && intent->ticket == ticket && intent->status == ClipboardIntent::Preparing)
            tracker.fail(ticket);
    };
    cancelPreparing(m_clipboardTicket);
    if (m_pendingClipboard) cancelPreparing(m_pendingClipboard->ticket);
}
bool FolderModelShim::copyFilterFrom(FolderModelShim* owner) {
    QPointer<FolderModel> projection = dynamic_cast<FolderModel*>(this);
    QPointer<FolderModel> source = dynamic_cast<FolderModel*>(owner);
    if (!projection || !source || projection == source) return projection && source;
    if (projection->thread() != source->thread() || QThread::currentThread() != projection->thread()) return false;
    // The shared editor may still hold a debounced draft for the source model.
    emit source->filterFlushRequested();
    if (!projection || !source) return false;
    if (projection->thread() != source->thread() || QThread::currentThread() != projection->thread()) return false;
    projection->copyFilter(*source);
    return projection && source;
}
bool FolderModelShim::attachSelectionContext(FolderModelShim* owner) {
    QPointer<FolderModel> projection = dynamic_cast<FolderModel*>(this);
    QPointer<FolderModel> source = dynamic_cast<FolderModel*>(owner);
    if (!projection || !source || projection == source) return false;
    if (projection->thread() != source->thread() || QThread::currentThread() != projection->thread()) return false;
    emit source->filterFlushRequested();
    if (!projection || !source) return false;
    if (projection->thread() != source->thread() || QThread::currentThread() != projection->thread()) return false;
    QObject::disconnect(m_selectionToOwner);
    QObject::disconnect(m_selectionFromOwner);
    projection->shareSelectionContext(*source);
    if (!projection || !source) return false;
    if (projection->thread() != source->thread() || QThread::currentThread() != projection->thread()) return false;
    m_selectionToOwner = connect(projection.data(), &FolderModel::selectionContextChanged, source.data(), &FolderModel::syncSelectionContext);
    m_selectionFromOwner = connect(source.data(), &FolderModel::selectionContextChanged, projection.data(), &FolderModel::syncSelectionContext);
    return true;
}
void FolderModelShim::copySelectionText(bool names) {
    queueClipboard(names ? ClipboardKind::Names : ClipboardKind::Paths);
}
void FolderModelShim::copySelectionUri() { queueClipboard(ClipboardKind::UriText); }
void FolderModelShim::copySelectionFiles() { queueClipboard(ClipboardKind::Files); }
void FolderModelShim::cutSelectionFiles() { queueClipboard(ClipboardKind::CutFiles); }
void FolderModelShim::copyUris(const QStringList& uris, int kind) {
    if (kind < 0 || kind > 4) return;
    queueClipboardSnapshot(uris, kind == 4 ? ClipboardKind::UriText : kind == 3 ? ClipboardKind::CutFiles : kind == 2 ? ClipboardKind::Files : kind == 1 ? ClipboardKind::Names : ClipboardKind::Paths);
}
void FolderModelShim::queueClipboard(ClipboardKind kind) {
    QVector<QString> uris;
    qsizetype bytes = 0;
    for (const auto& row : m_rows) if (row.selected) {
        const bool files = kind == ClipboardKind::Files || kind == ClipboardKind::CutFiles;
        const qsizetype multiplier = files ? 3 : 2;
        const auto uri = row.uri();
        const bool overflowing = uri.size() > (4 * 1024 * 1024 - bytes - 8) / multiplier;
        uris.append(uri);
        // Match shared admission exactly. Retain its first overflowing record so it
        // rejects the entire operation rather than publishing a truncated selection.
        if (overflowing) break;
        bytes += uri.size() * multiplier + (files ? 4 : 2);
    }
    queueClipboardSnapshot(uris, kind);
}
void FolderModelShim::queueClipboardSnapshot(const QVector<QString>& uris, ClipboardKind kind) {
    requireGuiThread(this);
    constexpr qsizetype limit = 4 * 1024 * 1024;
    QVector<QString> snapshot;
    qsizetype size = 0;
    quint64 ticket = 0;
    for (const auto& uri : uris) {
        if (!ticket) {
            ticket = ClipboardIntentTracker::instance().begin();
            m_pendingClipboard.reset();m_clipboardError.clear();
            if (!ticket) { m_clipboardError = tr("The clipboard counter is exhausted. Restart the application.");emit clipboardChanged();return; }
        }
        const bool files = kind == ClipboardKind::Files || kind == ClipboardKind::CutFiles;
        const qsizetype multiplier = files ? 3 : 2;
        if (uri.size() > (limit - size - 8) / multiplier) {
            m_clipboardError = files ? tr("The selection exceeds the file clipboard limit of 4 MiB.") : tr("The selection is too large to copy as text (4 MiB limit).");
            ClipboardIntentTracker::instance().fail(ticket);
            emit clipboardChanged();return;
        }
        size += uri.size() * multiplier + (files ? 4 : 2);
        snapshot.append(uri);
    }
    if (snapshot.isEmpty()) return;
    if (kind == ClipboardKind::CutFiles) ClipboardIntentTracker::instance().setCutUris(ticket, snapshot);
    ClipboardJob job{std::move(snapshot),kind,ticket};
    if (m_clipboardBusy) { m_pendingClipboard = std::move(job);emit clipboardChanged(); }
    else startClipboard(std::move(job));
}
void FolderModelShim::finishClipboard() {
    if (m_pendingClipboard) {
        auto pending = std::move(*m_pendingClipboard);m_pendingClipboard.reset();
        if (ClipboardIntentTracker::instance().current(pending.ticket)) { startClipboard(std::move(pending));return; }
        if (m_clipboardError.isEmpty()) m_clipboardError = tr("Clipboard preparation was cancelled because the clipboard changed or another copy started.");
    }
    m_clipboardBusy = false;emit clipboardChanged();
}
void FolderModelShim::startClipboard(ClipboardJob job) {
    m_clipboardTicket = job.ticket;m_clipboardBusy = true;
    m_clipboardCopyCount = job.kind == ClipboardKind::Files ? static_cast<int>(job.uris.size()) : 0;
    if (job.kind != ClipboardKind::Files && job.kind != ClipboardKind::CutFiles) {
        const bool names = job.kind == ClipboardKind::Names;
        const bool addresses = job.kind == ClipboardKind::UriText;
        m_clipboard.setFuture(QtConcurrent::run([snapshot = std::move(job.uris), names, addresses] {
            QStringList lines;
            for (const auto& uri : snapshot) {
                // Do not export credentials, signed queries or fragments as text.
                if (!uri.startsWith(QStringLiteral("file:///"))) {
                    const QUrl remote(uri, QUrl::StrictMode);
                    if (!remote.isValid() || remote.scheme().isEmpty() ||
                        (remote.host().isEmpty() && !remote.path().startsWith(u'/'))) {
                        lines.append(QStringLiteral("…"));
                    } else if (names) {
                        lines.append(remote.fileName(QUrl::FullyDecoded));
                    } else {
                        lines.append(remote.toString(QUrl::RemoveUserInfo | QUrl::RemoveQuery
                                                     | QUrl::RemoveFragment | QUrl::FullyEncoded));
                    }
                    continue;
                }
                if (addresses) {
                    lines.append(uri);
                    continue;
                }
                const auto encoded = names ? uri.mid(uri.lastIndexOf('/') + 1).toUtf8() : uri.mid(7).toUtf8();
                const auto bytes = QByteArray::fromPercentEncoding(encoded);
                const auto decoded = QString::fromUtf8(bytes);
                lines.append(decoded.toUtf8() == bytes ? decoded : names ? QString::fromUtf8(encoded) : uri);
            }
            const auto result = lines.join('\n');
            return result.size() * 2 <= 4 * 1024 * 1024 ? result : QString();
        }));
        emit clipboardChanged();
        return;
    }
    m_fileClipboard.setFuture(QtConcurrent::run([snapshot = std::move(job.uris), cut = job.kind == ClipboardKind::CutFiles]() mutable {
        FilePayload result;
        try {
            constexpr qsizetype pageSize = 10000;
            // Long paths can exceed the byte budget well before the record limit.
            qsizetype wireBytes = 0;
            for (const auto& uri : snapshot) {
                wireBytes += uri.toUtf8().size() + 2;
                if (wireBytes > 1024 * 1024) break;
            }
            const bool deferred = snapshot.size() > pageSize || wireBytes > 1024 * 1024;
            if (deferred) snapshot.removeDuplicates();
            for (qsizetype first = 0; first < snapshot.size(); first += pageSize) {
                const qsizetype limit = std::min(snapshot.size(),first + pageSize);
                ::rust::Vec<::rust::String> uris;
                uris.reserve(static_cast<size_t>(limit - first));
                for (qsizetype i = first; i < limit; ++i)
                    uris.push_back(::rust::String(snapshot[i].toStdString()));
                const auto payload = encode_file_clipboard(std::move(uris), cut);
                result.uriList = QByteArray(reinterpret_cast<const char*>(payload.uri_list.data()), static_cast<qsizetype>(payload.uri_list.size()));
                result.gnome = QByteArray(reinterpret_cast<const char*>(payload.gnome.data()), static_cast<qsizetype>(payload.gnome.size()));
                result.kde = QByteArray(reinterpret_cast<const char*>(payload.kde.data()), static_cast<qsizetype>(payload.kde.size()));
                result.text = QString::fromUtf8(payload.text.data(), static_cast<qsizetype>(payload.text.size()));
                if (deferred) result.pages.append(ClipboardPage{
                    std::move(result.uriList), result.gnome.mid(cut ? 3 : 4), std::move(result.text)});
            }
        } catch (const std::exception& error) {
            const auto code = QString::fromUtf8(error.what());
            if (code == QLatin1String("clipboard.invalid_uri"))
                result.error = tr("This path cannot be shared through the clipboard. Use Copy to… instead.");
            else
                //: %1 is diagnostic detail supplied by the operation or system service.
                result.error = tr("Could not prepare files for the clipboard: %1").arg(code);
        }
        return result;
    }));
    emit clipboardChanged();
}
// Read the projection only after the cursor settles. No delegate lookup or I/O.
QVariantMap FolderModelShim::speechRow(int row) const {
    const auto item = index(row, 0);
    if (!item.isValid()) return {};
    return {{"name",data(item,NameRole)}, {"type",data(item,TypeDescriptionRole)},
            {"directory",data(item,IsDirectoryRole)}, {"selected",data(item,SelectedRole)},
            {"bytes",data(item,SizeBytesRole)}, {"modified",data(item,ModifiedTextRole)}};
}
QVariant FolderModelShim::data(const QModelIndex& index, int role) const {
    if (!index.isValid() || index.column() != 0 || index.row() < 0 || index.row() >= count()) return {};
    const auto& row = m_rows.at(index.row());
    switch (role) {
    case Qt::DisplayRole:
    case NameRole: return row.name();
    case IsDirectoryRole: return row.directory;
    case IdentityRole: return QVariant::fromValue(row.id);
    case UriRole: return row.uri();
    case SelectedRole: return row.selected;
    case SizeRole: return QVariant::fromValue(row.size);
    case SizeBytesRole: return row.size < 0 ? QString() : QString::number(row.size);
    case ModifiedTextRole: return row.modifiedAvailable ? QString::number(row.modified) : QString();
    case ModifiedAvailableRole: return row.modifiedAvailable;
    case ExecuteBitsRole: return row.executeBits;
    case ModifiedNsecRole: return row.modifiedNsec;
    case ModifiedRole: return QVariant::fromValue(row.modified);
    case AllocatedRole: return QVariant::fromValue(row.allocated);
    case AllocatedBytesRole: return row.allocated < 0 ? QString() : QString::number(row.allocated);
    case ClassRole: return row.description->kindId;
    case NameHexRole: return row.description->nameHex;
    case MimeRole: return row.description->mime;
    case TypeDescriptionRole: return row.description->typeDescription;
    case IconRole: return row.description->icon;
    case LinkBadgeRole: return row.description->linkBadge;
    default: return {};
    }
}
QHash<int, QByteArray> FolderModelShim::roleNames() const {
    static const QHash<int, QByteArray> roles{{NameRole,"name"},{IsDirectoryRole,"isDirectory"},{IdentityRole,"entryId"},{UriRole,"entryUri"},{SelectedRole,"isSelected"},{SizeRole,"size"},{ModifiedRole,"modified"},{AllocatedRole,"allocated"},{ClassRole,"kindId"},{NameHexRole,"nameHex"},{MimeRole,"mime"},{IconRole,"iconSymbol"},{LinkBadgeRole,"linkBadge"},{SizeBytesRole,"sizeBytes"},{AllocatedBytesRole,"allocatedBytes"},{TypeDescriptionRole,"typeDescription"},{ModifiedAvailableRole,"modifiedAvailable"},{ModifiedNsecRole,"modifiedNsec"},{ModifiedTextRole,"modifiedText"},{ExecuteBitsRole,"executeBits"}};
    return roles;
}
void FolderModelShim::update_selection(::rust::Slice<const SelectionChange> changes) {
    requireGuiThread(this);
    int first = count(), last = -1;
    for (const auto& change : changes) {
        if (change.row < 0 || change.row >= count()) continue;
        if (m_rows[change.row].selected == change.selected) continue;
        m_rows[change.row].selected = change.selected;
        first = std::min(first, change.row);
        last = std::max(last, change.row);
    }
    if (last >= first) emit dataChanged(index(first), index(last), {SelectedRole});
}
bool FolderModelShim::reorder_rows(::rust::Slice<const uint64_t> identities) {
    requireGuiThread(this);
    if (identities.size() != static_cast<size_t>(count())) return false;
    QHash<quint64,int> positions;
    positions.reserve(count());
    bool unchanged = true;
    for (int row=0; row<count(); ++row) {
        const auto id = m_rows.at(row).id;
        positions.insert(id,row);
        // An overwrite means the current model has duplicate identities.
        if (positions.size() != row + 1) return false;
        unchanged = unchanged && id == identities[static_cast<size_t>(row)];
    }
    if (unchanged) return true;
    QVector<int> permutation, inverse(count(), -1);
    permutation.reserve(count());
    for (size_t next=0; next<identities.size(); ++next) {
        const auto found = positions.constFind(identities[next]);
        if (found == positions.cend() || inverse[*found] != -1) return false;
        const int row = static_cast<int>(next);
        permutation.append(*found);
        inverse[*found] = row;
    }
    QVector<CachedRow> ordered;
    ordered.reserve(count());
    emit layoutAboutToBeChanged({}, VerticalSortHint);
    // Views can register persistent indexes in layoutAboutToBeChanged handlers.
    const auto before = persistentIndexList();
    QModelIndexList after;
    after.reserve(before.size());
    for (const auto& previous : before) after.append(index(inverse[previous.row()], previous.column()));
    for (const int old : permutation) ordered.append(std::move(m_rows[old]));
    m_rows.swap(ordered);
    changePersistentIndexList(before, after);
    emit layoutChanged({}, VerticalSortHint);
    return true;
}
bool FolderModelShim::update_rows(::rust::Slice<const RowInsertion> updates) {
    requireGuiThread(this);
    int previous=-1;
    for(const auto& update:updates) {
        if(update.row<=previous || update.row>=count() || update.entry.id!=m_rows[update.row].id) return false;
        previous=update.row;
    }
    struct Change { int first; int last; QList<int> roles; };
    QVector<Change> changes;
    BatchText shared;
    for (const auto& update : updates) {
        auto& cached = m_rows[update.row];
        const auto& entry = update.entry;
        QList<int> roles;
        auto replace = [&](auto& current, const auto& value, int role) {
            if (current == value) return;
            current = value;
            roles.append(role);
        };
        auto projected = shared.project(entry);
        const bool uriChanged = cached.uri() != projected.uri();
        if (cached.name() != projected.name()) roles.append(NameRole);
        if (roles.contains(NameRole)) roles.append(Qt::DisplayRole);
        if (uriChanged) roles.append(UriRole);
        cached.label = std::move(projected.label);
        replace(cached.directory, entry.directory, IsDirectoryRole);
        if (cached.size != entry.size) {
            cached.size = entry.size;
            roles.append(SizeRole); roles.append(SizeBytesRole);
        }
        if (cached.modified != entry.modified || cached.modifiedAvailable != entry.modified_available)
            roles.append(ModifiedTextRole);
        replace(cached.modified, entry.modified, ModifiedRole);
        replace(cached.modifiedAvailable, entry.modified_available, ModifiedAvailableRole);
        replace(cached.executeBits, entry.execute_bits, ExecuteBitsRole);
        replace(cached.modifiedNsec, entry.modified_nsec, ModifiedNsecRole);
        if (cached.allocated != entry.allocated) {
            cached.allocated = entry.allocated;
            roles.append(AllocatedRole); roles.append(AllocatedBytesRole);
        }
        auto next = std::move(projected.description);
        if (cached.description->nameHex != next->nameHex) roles.append(NameHexRole);
        const auto& old = *cached.description;
        if (old.kindId != next->kindId) roles.append(ClassRole);
        if (old.mime != next->mime) roles.append(MimeRole);
        if (old.typeDescription != next->typeDescription) roles.append(TypeDescriptionRole);
        if (old.icon != next->icon) roles.append(IconRole);
        if (old.linkBadge != next->linkBadge) roles.append(LinkBadgeRole);
        if (!(old == *next)) cached.description = std::move(next);
        // Selection belongs to the stable ID. A refreshed UiRow has no authority
        // to clear it, even when every metadata field changes.
        if (roles.isEmpty()) continue;
        if (!changes.isEmpty() && changes.last().last + 1 == update.row && changes.last().roles == roles)
            changes.last().last = update.row;
        else
            changes.append({update.row, update.row, roles});
    }
    // Publish only after the complete patch, so observers never see half-refreshed
    // cached rows. No-op survivor rows intentionally emit no callbacks.
    for (const auto& change : changes)
        emit dataChanged(index(change.first, 0), index(change.last, 0), change.roles);
    return true;
}
bool FolderModelShim::patch_rows(::rust::Slice<const int32_t> removed, ::rust::Slice<const RowInsertion> inserted) {
    requireGuiThread(this);
    if (removed.size() > static_cast<size_t>(count())) return false;
    int previous = -1;
    for (const auto row : removed) {
        if (row <= previous || row >= count()) return false;
        previous = row;
    }
    const auto remaining = static_cast<size_t>(count()) - removed.size();
    if (inserted.size() > static_cast<size_t>(std::numeric_limits<int>::max()) - remaining) return false;
    size_t projected = remaining;
    previous = -1;
    for (const auto& insertion : inserted) {
        if (insertion.row <= previous || static_cast<size_t>(insertion.row) > projected) return false;
        previous = insertion.row;
        ++projected;
    }
    // Remove backwards so original row numbers remain valid, grouping adjacent intervals.
    size_t cursor = removed.size();
    while (cursor) {
        const int last = removed[cursor - 1];
        int first = last;
        --cursor;
        while (cursor && removed[cursor - 1] == first - 1) first = removed[--cursor];
        beginRemoveRows({}, first, last);
        m_rows.remove(first, last - first + 1);
        endRemoveRows();
    }
    cursor = 0;
    while (cursor < inserted.size()) {
        const size_t start = cursor;
        const int first = inserted[start].row;
        ++cursor;
        while (cursor < inserted.size() && inserted[cursor].row == inserted[cursor - 1].row + 1) ++cursor;
        const int length = static_cast<int>(cursor - start);
        beginInsertRows({}, first, first + length - 1);
        m_rows.insert(first, length, CachedRow{});
        BatchText shared;
        for (size_t offset = start; offset < cursor; ++offset) {
            const auto& row = inserted[offset].entry;
            m_rows[inserted[offset].row] = shared.project(row);
        }
        endInsertRows();
    }
    if (!removed.empty() || !inserted.empty()) emit countChanged();
    return true;
}
void FolderModelShim::clear_rows(bool directoryChanged) {
    requireGuiThread(this);
    if (directoryChanged) {
        const bool hadRows = !m_rows.isEmpty();
        beginResetModel();
        m_rows.clear();
        endResetModel();
        if (hadRows) emit countChanged();
        return;
    }
    if (m_rows.isEmpty()) return;
    beginRemoveRows({},0,count()-1);
    m_rows.clear();
    endRemoveRows();
    emit countChanged();
}
void FolderModelShim::append_rows(::rust::Slice<const UiRow> rows) {
    requireGuiThread(this);
    if (rows.empty() || rows.size() > static_cast<size_t>(std::numeric_limits<int>::max() - count())) return;
    const int first=count();
    beginInsertRows({}, first, first + static_cast<int>(rows.size()) - 1);
    BatchText shared;
    for (const auto& row : rows) {
        m_rows.append(shared.project(row));
    }
    if (qEnvironmentVariableIntValue("HICS_FM_TEST_LIST_BATCHES") == 1 && objectName() == "folderModel") {
        int position = first;
        for (const auto& row : rows) {
            const auto item = index(position++, 0);
            if (data(item, NameRole).toString() != BatchText::text(row.name)
                || data(item, UriRole).toString() != BatchText::text(row.uri))
                qFatal("published name or URI differs from the source row");
        }
        qInfo("LIST_BATCH %d %d", first, count() - first);
        if (first == 0 && (!data(index(0,0), IsDirectoryRole).toBool()
            || !data(index(0,0), SizeBytesRole).toString().isEmpty()
            || !data(index(0,0), AllocatedBytesRole).toString().isEmpty()))
            qFatal("directory size was fabricated");
    }
    endInsertRows(); emit countChanged();
}
}
