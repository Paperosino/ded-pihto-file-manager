#pragma once
#include <QStringList>
#include "deferred_files.h"
#include <QMetaObject>
#include <QAbstractListModel>
#include <QByteArray>
#include <QString>
#include <QFutureWatcher>
#include <QVector>
#include <optional>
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
    Q_PROPERTY(bool clipboardBusy READ clipboardBusy NOTIFY clipboardChanged)
    Q_PROPERTY(QString clipboardError READ clipboardError NOTIFY clipboardChanged)
public:
    explicit FolderModelShim(QObject* parent = nullptr);
    ~FolderModelShim() override;
    bool clipboardBusy() const { return m_clipboardBusy; }
    QString clipboardError() const { return m_clipboardError; }
    Q_INVOKABLE void bindAccessibleView(QObject *view);
    Q_INVOKABLE void announceAccessibleFocus(QObject *view, int row);
    Q_INVOKABLE QVariantMap speechRow(int row) const;
    Q_INVOKABLE bool attachSelectionContext(FolderModelShim* owner);
    Q_INVOKABLE bool copyFilterFrom(FolderModelShim* owner);
    Q_INVOKABLE void copySelectionText(bool names);
    Q_INVOKABLE void copySelectionFiles();
    Q_INVOKABLE void cutSelectionFiles();
    Q_INVOKABLE void copyUris(const QStringList& uris, int kind);
    enum Role { NameRole = Qt::UserRole + 1, IsDirectoryRole, IdentityRole, UriRole, SelectedRole, SizeRole, ModifiedRole, AllocatedRole, ClassRole, NameHexRole, MimeRole, IconRole, LinkBadgeRole, SizeBytesRole, AllocatedBytesRole, TypeDescriptionRole, ModifiedAvailableRole, ModifiedNsecRole, ModifiedTextRole };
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
    void countChanged();
    void clipboardChanged();
private:
    QMetaObject::Connection m_selectionToOwner, m_selectionFromOwner;
    struct CachedRow { QString name; QString uri; bool directory; quint64 id; bool selected = false; qint64 size = -1; qint64 modified = 0; qint64 allocated = -1; QString kindId; QString nameHex; QString mime; QString icon; QString linkBadge; QString typeDescription; bool modifiedAvailable = false; quint32 modifiedNsec = 0; };
    QVector<CachedRow> m_rows;
    enum class ClipboardKind { Paths, Names, Files, CutFiles };
    struct ClipboardJob { QVector<QString> uris; ClipboardKind kind; quint64 ticket; };
    std::optional<ClipboardJob> m_pendingClipboard;
    void queueClipboard(ClipboardKind kind);
    void queueClipboardSnapshot(const QVector<QString>& uris, ClipboardKind kind);
    void startClipboard(ClipboardJob job);
    void finishClipboard();
    struct FilePayload { QVector<ClipboardPage> pages; QByteArray uriList, gnome, kde; QString text, error; };
    QFutureWatcher<FilePayload> m_fileClipboard;
    quint64 m_clipboardTicket = 0;
    QFutureWatcher<QString> m_clipboard;
    QString m_clipboardError;
    bool m_clipboardBusy = false;
};
}
