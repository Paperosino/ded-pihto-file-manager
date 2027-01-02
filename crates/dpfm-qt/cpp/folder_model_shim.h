#pragma once
#include <array>
#include <variant>
#include <QStringList>
#include "deferred_files.h"
#include <QMetaObject>
#include <QTimer>
#include <QAbstractListModel>
#include <QByteArray>
#include <QString>
#include <QFutureWatcher>
#include <QVector>
#include <optional>
#include <memory>
#include <functional>
#include <utility>
#include "rust/cxx.h"

namespace hics {
// Worker-only database access; UI calls return empty before any MIME lookup.
int32_t compare_local_names(::rust::Str left, ::rust::Str right);
QString mime_theme_key(const QString& mime);
QString hics_mime_description(const QString& mime);
struct UiRow;
struct RowInsertion;
struct SelectionChange;
// Projection cache only: data() never enters Rust or performs filesystem access.
class FolderModelShim : public QAbstractListModel {
    Q_OBJECT
    Q_PROPERTY(int count READ count NOTIFY countChanged)
    Q_PROPERTY(bool listingFeedbackDue READ listingFeedbackDue NOTIFY listingFeedbackDueChanged)
    Q_PROPERTY(bool clipboardBusy READ clipboardBusy NOTIFY clipboardChanged)
    Q_PROPERTY(QString clipboardError READ clipboardError NOTIFY clipboardChanged)
public:
    explicit FolderModelShim(QObject* parent = nullptr);
    ~FolderModelShim() override;
    bool listingFeedbackDue() const { return m_listingFeedbackDue; }
    void arm_listing_feedback(int32_t elapsedMs);
    void stop_listing_feedback();
    bool clipboardBusy() const { return m_clipboardBusy; }
    QString clipboardError() const { return m_clipboardError; }
    Q_INVOKABLE void bindAccessibleView(QObject *view);
    Q_INVOKABLE QVariantMap speechRow(int row) const;
    Q_INVOKABLE bool attachSelectionContext(FolderModelShim* owner);
    Q_INVOKABLE bool copyFilterFrom(FolderModelShim* owner);
    Q_INVOKABLE void copySelectionUri();
    Q_INVOKABLE void copySelectionText(bool names);
    Q_INVOKABLE void copySelectionFiles();
    Q_INVOKABLE void cutSelectionFiles();
    Q_INVOKABLE void copyUris(const QStringList& uris, int kind);
    enum Role { NameRole = Qt::UserRole + 1, IsDirectoryRole, IdentityRole, UriRole, SelectedRole, SizeRole, ModifiedRole, AllocatedRole, ClassRole, NameHexRole, MimeRole, IconRole, LinkBadgeRole, SizeBytesRole, AllocatedBytesRole, TypeDescriptionRole, ModifiedAvailableRole, ModifiedNsecRole, ModifiedTextRole, ExecuteBitsRole };
    int count() const { return static_cast<int>(m_rows.size()); }
    int rowCount(const QModelIndex& parent = {}) const override { return parent.isValid() ? 0 : count(); }
    QVariant data(const QModelIndex&, int role) const override;
    QHash<int, QByteArray> roleNames() const override;
    void clear_rows(bool directoryChanged);
    bool reorder_rows(::rust::Slice<const uint64_t> identities);
    bool update_rows(::rust::Slice<const RowInsertion> updates);
    bool patch_rows(::rust::Slice<const int32_t> removed, ::rust::Slice<const RowInsertion> inserted);
    // Native one-shot observer at the boundary between the worker and GUI.
    std::function<void(uint64_t)> publicationObserver;
    void pattern_checkpoint(uint64_t generation) {
        auto notify = std::exchange(publicationObserver, {});
        if (notify) notify(generation);
    }
    void update_selection(::rust::Slice<const SelectionChange> changes);
    void append_rows(::rust::Slice<const UiRow> rows);
signals:
    // Commit the shared editor draft before copying the filter to another model.
    void filterFlushRequested();
    void listingFeedbackDueChanged();
    void countChanged();
    void clipboardChanged();
    void filesCopiedToClipboard(int count);
private:
    QTimer m_listingDelay;
    bool m_listingFeedbackDue = false;
    QMetaObject::Connection m_selectionToOwner, m_selectionFromOwner;
    struct Description {
        QString kindId, mime, icon, linkBadge, typeDescription, nameHex, prefix;
        bool operator==(const Description& other) const {
            return kindId == other.kindId && mime == other.mime && icon == other.icon
                && linkBadge == other.linkBadge && typeDescription == other.typeDescription
                && nameHex == other.nameHex && prefix == other.prefix;
        }
    };
    struct BatchText;
    struct CachedRow {
        struct Literal { QString name, uri; };
        struct Leaf {
            std::array<char, 15> bytes{};
            quint8 size = 0;
            QString text() const { return QString::fromLatin1(bytes.data(), size); }
        };
        // Keep short, already encoded leaves inline. All other paths retain
        // their exact display and URI strings independently.
        using Label = std::variant<std::shared_ptr<const Literal>, Leaf>;
        Label label;
        std::shared_ptr<const Description> description;
        QString name() const {
            if (const auto* leaf = std::get_if<Leaf>(&label))
                return QChar(0x2068) + leaf->text() + QChar(0x2069);
            return std::get<0>(label)->name;
        }
        QString uri() const {
            if (const auto* leaf = std::get_if<Leaf>(&label))
                return description->prefix + leaf->text();
            return std::get<0>(label)->uri;
        }
        quint64 id;
        qint64 size, modified, allocated;
        quint32 modifiedNsec;
        bool directory, modifiedAvailable, selected, executeBits;
    };
    QVector<CachedRow> m_rows;
    enum class ClipboardKind { Paths, Names, Files, CutFiles, UriText };
    struct ClipboardJob { QVector<QString> uris; ClipboardKind kind; quint64 ticket; };
    std::optional<ClipboardJob> m_pendingClipboard;
    void queueClipboard(ClipboardKind kind);
    void queueClipboardSnapshot(const QVector<QString>& uris, ClipboardKind kind);
    void startClipboard(ClipboardJob job);
    void finishClipboard();
    struct FilePayload { QVector<ClipboardPage> pages; QByteArray uriList, gnome, kde; QString text, error; };
    QFutureWatcher<FilePayload> m_fileClipboard;
    quint64 m_clipboardTicket = 0;
    int m_clipboardCopyCount = 0;
    QFutureWatcher<QString> m_clipboard;
    QString m_clipboardError;
    bool m_clipboardBusy = false;
};
}
