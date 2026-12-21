#include "folder_model_shim.h"
#include <QAccessibleObject>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>

namespace hics {
namespace {
using Event = QAccessibleTableModelChangeEvent;
using Model = FolderModelShim;

QRect bounds(QQuickItem *item) {
    if (!item || !item->isVisible())
        return {};
    return QRectF(item->mapToGlobal(QPointF()), item->size()).toAlignedRect();
}

// Rows have no QObject. Qt owns their registered interfaces until removal or
// destruction of this host. A persistent index follows sorts and insertions.
class Row final : public QAccessibleInterface, public QAccessibleActionInterface {
  public:
    Row(QQuickItem *host, QModelIndex idx) : host(host), idx(idx) {}
    bool isValid() const override { return host && idx.isValid(); }
    QObject *object() const override { return nullptr; }
    QWindow *window() const override { return host ? host->window() : nullptr; }
    QAccessibleInterface *parent() const override {
        return host ? QAccessible::queryAccessibleInterface(host) : nullptr;
    }
    int childCount() const override { return 0; }
    int indexOfChild(const QAccessibleInterface *) const override { return -1; }
    QAccessibleInterface *child(int) const override { return nullptr; }
    QAccessibleInterface *childAt(int, int) const override { return nullptr; }
    QAccessible::Role role() const override { return QAccessible::ListItem; }
    void setText(QAccessible::Text, const QString &) override {}
    QRect rect() const override {
        if (!isValid())
            return {};
        QVariant item;
        QMetaObject::invokeMethod(host, "itemAtIndex", Q_RETURN_ARG(QVariant, item),
                                  Q_ARG(QVariant, idx.row()));
        return bounds(item.value<QQuickItem *>()).intersected(bounds(host));
    }
    QString text(QAccessible::Text type) const override {
        if (!isValid())
            return {};
        if (type == QAccessible::Name)
            return idx.data(Model::NameRole).toString();
        if (type != QAccessible::Description)
            return {};
        QVariant description;
        QMetaObject::invokeMethod(host, "rowDetails", Q_RETURN_ARG(QVariant, description),
                                  Q_ARG(QVariant, idx.row()),
                                  Q_ARG(QVariant, idx.data(Model::TypeDescriptionRole)),
                                  Q_ARG(QVariant, idx.data(Model::IsDirectoryRole)),
                                  Q_ARG(QVariant, idx.data(Model::SizeBytesRole)),
                                  Q_ARG(QVariant, idx.data(Model::ModifiedAvailableRole).toBool()
                                                      ? idx.data(Model::ModifiedTextRole)
                                                      : QVariant()));
        return description.toString();
    }
    QAccessible::State state() const override {
        QAccessible::State s;
        if (!isValid()) {
            s.invalid = true;
            return s;
        }
        s.focusable = s.selectable = true;
        s.focused = host->property("focusedRow").toInt() == idx.row();
        s.selected = idx.data(Model::SelectedRole).toBool();
        s.offscreen = rect().isEmpty();
        s.disabled = !host->isEnabled();
        return s;
    }
    void *interface_cast(QAccessible::InterfaceType t) override {
        return t == QAccessible::ActionInterface ? static_cast<QAccessibleActionInterface *>(this) : nullptr;
    }
    QStringList keyBindingsForAction(const QString &) const override { return {}; }
    QStringList actionNames() const override {
        QStringList actions{pressAction(), showMenuAction(), setFocusAction(),
                            "click",       "showMenu",       "setFocus"};
        if (idx.data(Model::IsDirectoryRole).toBool())
            actions << "expand";
        actions.removeDuplicates();
        return actions;
    }
    void doAction(const QString &action) override {
        if (!isValid() || !actionNames().contains(action))
            return;
        const QString command = action == setFocusAction() || action == "setFocus"   ? "focus"
                                : action == showMenuAction() || action == "showMenu" ? "contextMenu"
                                                                                     : "open";
        QMetaObject::invokeMethod(host, "rowCommand", Q_ARG(QVariant, idx.row()), Q_ARG(QVariant, command));
    }
    QPointer<QQuickItem> host;
    QPersistentModelIndex idx;
};

class Host final : public QAccessibleObject {
  public:
    Host(QQuickItem *item, QAbstractItemModel *model) : QAccessibleObject(item), host(item), model(model) {
        QObject::connect(model, &QAbstractItemModel::rowsInserted, &guard,
                         [this](const QModelIndex &, int a, int b) { notify(Event::RowsInserted, a, b); });
        QObject::connect(model, &QAbstractItemModel::rowsRemoved, &guard,
                         [this](const QModelIndex &, int a, int b) {
                             prune();
                             notify(Event::RowsRemoved, a, b);
                         });
        QObject::connect(model, &QAbstractItemModel::dataChanged, &guard,
                         [this](const QModelIndex &a, const QModelIndex &b) {
                             notify(Event::DataChanged, a.row(), b.row());
                         });
        QObject::connect(model, &QAbstractItemModel::modelReset, &guard, [this] {
            prune();
            notify(Event::ModelReset, -1, -1);
        });
        QObject::connect(model, &QAbstractItemModel::layoutChanged, &guard, [this] {
            if (childCount())
                notify(Event::DataChanged, 0, childCount() - 1);
        });
    }
    bool belongsTo(QAbstractItemModel *source) const { return source == model; }
    ~Host() override {
        for (auto id : rows)
            QAccessible::deleteAccessibleInterface(id);
    }
    void prune() {
        for (auto i = rows.begin(); i != rows.end();) {
            if (i.key().isValid()) {
                ++i;
                continue;
            }
            QAccessible::deleteAccessibleInterface(i.value());
            i = rows.erase(i);
        }
    }
    void notify(Event::ModelChangeType change, int first, int last) {
        if (!host)
            return;
        Event event(host, change);
        event.setFirstRow(first);
        event.setLastRow(last);
        event.setFirstColumn(0);
        event.setLastColumn(0);
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_A11Y") == 1 ||
            qEnvironmentVariableIntValue("HICS_FM_TEST_LIST_BATCHES") == 1)
            qInfo("AT_RANGE %d %d %d %d", int(event.modelChangeType()), event.firstRow(), event.lastRow(),
                  childCount());
        QAccessible::updateAccessibility(&event);
    }
    QAccessibleInterface *parent() const override {
        for (auto *p = host ? host->parentItem() : nullptr; p; p = p->parentItem()) {
            auto *iface = QAccessible::queryAccessibleInterface(p);
            if (iface && iface->indexOfChild(this) >= 0)
                return iface;
        }
        return window() ? QAccessible::queryAccessibleInterface(window()) : nullptr;
    }
    QWindow *window() const override { return host ? host->window() : nullptr; }
    int childCount() const override { return model ? model->rowCount() : 0; }
    QAccessibleInterface *child(int n) const override {
        if (!host || n < 0 || n >= childCount())
            return nullptr;
        const auto idx = model->index(n, 0);
        auto &id = rows[idx];
        if (!id)
            id = QAccessible::registerAccessibleInterface(new Row(host, idx));
        return QAccessible::accessibleInterface(id);
    }
    int indexOfChild(const QAccessibleInterface *item) const override {
        auto *row = dynamic_cast<const Row *>(item);
        return row && row->host == host ? row->idx.row() : -1;
    }
    QAccessibleInterface *focusChild() const override {
        return host ? child(host->property("focusedRow").toInt()) : nullptr;
    }
    QRect rect() const override { return bounds(host); }
    QAccessible::Role role() const override {
        return host && host->property("role").toString() == "table" ? QAccessible::Table : QAccessible::List;
    }
    QAccessible::State state() const override {
        QAccessible::State s;
        s.focusable = s.multiSelectable = true;
        s.invisible = !host || !host->isVisible();
        s.disabled = !host || !host->isEnabled();
        return s;
    }
    QString text(QAccessible::Text t) const override {
        if (host && (t == QAccessible::Name || t == QAccessible::Description))
            return host->property(t == QAccessible::Name ? "rowTitle" : "rowSummary").toString();
        return {};
    }

  private:
    QPointer<QQuickItem> host;
    QPointer<QAbstractItemModel> model;
    mutable QHash<QPersistentModelIndex, QAccessible::Id> rows;
    QObject guard;
};
QAccessibleInterface *factory(const QString &key, QObject *object) {
    if (key != QLatin1String(object->metaObject()->className()) ||
        object->metaObject()->indexOfProperty("rowOwner") < 0)
        return nullptr;
    auto *item = qobject_cast<QQuickItem *>(object);
    auto *model = object->property("rowModel").value<QAbstractItemModel *>();
    return item && model ? new Host(item, model) : nullptr;
}
} // namespace
void FolderModelShim::bindAccessibleView(QObject *view) {
    auto *item = qobject_cast<QQuickItem *>(view);
    if (!item || item->property("rowModel").value<QAbstractItemModel *>() != this)
        return;
    // Accessible attached properties may cause a lookup before the model binding runs.
    if (auto *old = QAccessible::queryAccessibleInterface(item)) {
        if (auto *current = dynamic_cast<Host *>(old); current && current->belongsTo(this))
            return;
        QAccessible::deleteAccessibleInterface(QAccessible::uniqueId(old));
    }
    QAccessible::registerAccessibleInterface(new Host(item, this));
}
void FolderModelShim::announceAccessibleFocus(QObject *view, int row) {
    if (!QAccessible::isActive() || !view || row < 0 || row >= rowCount())
        return;
    auto *host = dynamic_cast<Host *>(QAccessible::queryAccessibleInterface(view));
    if (!host || !host->belongsTo(this))
        return;
    if (auto *child = host->child(row)) {
        QAccessibleEvent event(child, QAccessible::Focus);
        QAccessible::updateAccessibility(&event);
    }
}
void installVirtualRows() {
    static const bool installed = [] {
        QAccessible::installFactory(factory);
        return true;
    }();
    Q_UNUSED(installed);
}
} // namespace hics
