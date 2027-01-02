#include "motion_mode.h"
// QTest drives the actual window. Check the synchronized scene, then time
// the corresponding swap. Never attribute a queued older frame to a new key.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <memory>
#include <QTimer>
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>

namespace {
qint64 stamp() {
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}

class Actions final : public QObject {
    QQuickWindow *window = nullptr;
    const int count = qEnvironmentVariableIntValue("ACTION_ROWS");
    enum Stage {
        Start,
        Selected,
        Icons,
        List,
        Rename,
        Cancel,
        Menu,
        Dismiss,
        Properties,
        Match,
        Extend,
        Clear,
        Filter,
        Result,
        Refresh,
        Closing,
        Done
    };
    Stage stage = Start;
    std::unique_ptr<QSignalSpy> refreshed;
    qint64 began = 0;
    std::atomic<int> synchronized{-1};
    QJsonObject times;

    static QString plain(QString name) {
        if (name.startsWith(QChar(0x2068)) && name.endsWith(QChar(0x2069)))
            return name.mid(1, name.size() - 2);
        return name;
    }
    QQuickItem *visible(const char *id) const {
        for (auto *item : window->findChildren<QQuickItem *>(id))
            if (item->isVisible() && item->opacity() > 0 && item->width() > 0 && item->height() > 0)
                return item;
        return nullptr;
    }
    QQuickItem *row(const char *id, int size) const {
        auto *view = visible(id);
        if (!view || view->property("count").toInt() != size)
            return nullptr;
        auto *content = view->property("contentItem").value<QQuickItem *>();
        if (!content)
            return nullptr;
        for (auto *child : content->childItems()) {
            bool valid = false;
            if (child->property("index").toInt(&valid) != 0 || !valid || !child->isVisible() ||
                child->opacity() <= 0 ||
                !child->mapRectToItem(view, child->boundingRect()).intersects(view->boundingRect()))
                continue;
            if (plain(child->property("name").toString()) == (size == 1 ? "zoo" : "entry-000000"))
                return child;
        }
        return nullptr;
    }
    bool popup(const char *name) const {
        auto *object = window->findChild<QObject *>(name);
        return object && object->property("opened").toBool();
    }
    bool ready() const {
        auto *model = window->property("folder").value<QObject *>();
        if (!model || model->property("busy").toBool())
            return false;
        switch (stage) {
        case Start:
            return window->isActive() && row("listViewport", count);
        case Selected: {
            auto *item = row("listViewport", count);
            return item && item->property("isSelected").toBool();
        }
        case Icons:
            return row("gridViewport", count);
        case List:
            return row("listViewport", count);
        case Rename:
            return visible("newFolderEditor") &&
                   visible("newFolderEditor")->property("text") == "entry-000000";
        case Cancel:
            return !visible("newFolderEditor");
        case Menu:
            return popup("fileContextMenu");
        case Dismiss:
            return !popup("fileContextMenu") && !visibleMenu();
        case Properties:
            return popup("propertiesDialog") && visible("propertiesDisplayName") &&
                   plain(visible("propertiesDisplayName")->property("text").toString()) == "entry-000000";
        case Match:
            return !model->property("typeAheadSearching").toBool() &&
                   model->property("typeAheadMatch").toString() == "zebra";
        case Extend:
            return !model->property("typeAheadSearching").toBool() &&
                   model->property("typeAheadMatch").toString() == "zoo" &&
                   window->findChild<QObject *>("typeAheadInput") &&
                   window->findChild<QObject *>("typeAheadInput")->property("text").toString() == "zo";
        case Clear:
            return model->property("typeAheadMatch").toString().isEmpty();
        case Filter:
            return visible("filterNeedle") && visible("filterNeedle")->hasActiveFocus();
        case Refresh:
            if (!refreshed || refreshed->isEmpty() || model->property("refreshing").toBool())
                return false;
            [[fallthrough]];
        case Result:
            return row("listViewport", 1) && visible("filterNeedle") &&
                   visible("filterNeedle")->property("text").toString() == "o";
        case Closing:
        case Done:
            return false;
        }
        return false;
    }
    bool visibleMenu() const {
        auto *menu = window->findChild<QObject *>("fileContextMenu");
        return menu && menu->property("visible").toBool();
    }
    void key(Stage next, Qt::Key code, Qt::KeyboardModifiers modifiers = {}) {
        stage = next;
        began = stamp();
        QTest::keyClick(window, code, modifiers);
    }
    void data() {
        auto *model = qobject_cast<QAbstractItemModel *>(window->property("folder").value<QObject *>());
        if (!model || model->rowCount() != count)
            qFatal("wrong model");
        const int role = model->roleNames().key("name", -1);
        if (role < 0)
            qFatal("no name role");
        std::array<qint64, 1001> samples{};
        for (int i = 0; auto &ns : samples) {
            const int r = (i++ * 7919) % (count - 1);
            const auto idx = model->index(r, 0);
            const auto start = stamp();
            const auto value = model->data(idx, role);
            ns = stamp() - start;
            if (plain(value.toString()) != QString("entry-%1").arg(r, 6, 10, QChar('0')))
                qFatal("wrong row");
        }
        std::sort(samples.begin(), samples.end());
        times.insert("data", samples.at(samples.size() / 2));
    }
    void advance(qint64 t) {
        const auto elapsed = t - began;
        switch (stage) {
        case Start: {
            auto *item = row("listViewport", count);
            if (!item)
                return;
            stage = Selected;
            QTest::mouseClick(window, Qt::LeftButton, {},
                              item->mapToScene(item->boundingRect().center()).toPoint());
            break;
        }
        case Selected:
            if (count == 100000)
                key(Match, Qt::Key_Z);
            else {
                data();
                key(Icons, Qt::Key_1, Qt::ControlModifier);
            }
            break;
        case Icons:
            times.insert("icons", elapsed);
            key(List, Qt::Key_2, Qt::ControlModifier);
            break;
        case List:
            times.insert("list", elapsed);
            key(Rename, Qt::Key_F2);
            break;
        case Rename:
            times.insert("rename", elapsed);
            key(Cancel, Qt::Key_Escape);
            break;
        case Cancel:
            key(Menu, Qt::Key_Menu);
            break;
        case Menu:
            times.insert("menu", elapsed);
            key(Dismiss, Qt::Key_Escape);
            break;
        case Dismiss:
            key(Properties, Qt::Key_Return, Qt::AltModifier);
            break;
        case Properties:
            times.insert("properties", elapsed);
            stage = Done;
            break;
        case Match:
            times.insert("typeahead", elapsed);
            key(Extend, Qt::Key_O);
            break;
        case Extend:
            times.insert("extend", elapsed);
            key(Clear, Qt::Key_Escape);
            break;
        case Clear:
            key(Filter, Qt::Key_F, Qt::ControlModifier);
            break;
        case Filter: {
            auto *model = qobject_cast<QAbstractItemModel *>(window->property("folder").value<QObject *>());
            if (!model || model->rowCount() != count)
                qFatal("filter started with wrong model");
            // Static fixture. A refresh must not restore the full directory
            // between the first removal and the synchronized filtered frame.
            connect(model, &QAbstractItemModel::rowsInserted, this, [this] {
                if (stage == Result || stage == Refresh) {
                    fprintf(stderr, "unexpected row insertion during stage %d\n", int(stage));
                    qFatal("filter republished discarded rows");
                }
            });
            connect(model, &QAbstractItemModel::modelReset, this, [this] {
                if (stage == Result || stage == Refresh) {
                    fprintf(stderr, "unexpected model reset during stage %d\n", int(stage));
                    qFatal("filter reset the model");
                }
            });
            connect(model, &QAbstractItemModel::rowsAboutToBeRemoved, this, [this] {
                if (stage == Result && !times.contains("before_remove"))
                    times.insert("before_remove", stamp() - began);
            });
            connect(model, &QAbstractItemModel::rowsRemoved, this, [this] {
                if (stage == Result)
                    times.insert("after_remove", stamp() - began);
            });
            key(Result, Qt::Key_O);
            break;
        }
        case Result: {
            times.insert("filter", elapsed);
            // Outside the timed interval: prove a completed rescan keeps the
            // projection throughout, including intermediate model signals.
            auto *model = window->property("folder").value<QObject *>();
            refreshed = std::make_unique<QSignalSpy>(model, SIGNAL(refreshApplied()));
            if (!refreshed->isValid())
                qFatal("missing refresh signal");
            key(Refresh, Qt::Key_F5);
            break;
        }
        case Refresh:
            stage = Closing;
            began = stamp();
            if (!window->close() || window->isVisible())
                qFatal("close refused");
            times.insert("close", stamp() - began);
            stage = Done;
            break;
        case Closing:
        case Done:
            return;
        }
        if (stage == Done) {
            // QTest can deliver nested frames before the outer key handler returns.
            if (times.contains("rows"))
                return;
            times.insert("rows", count);
            fprintf(stdout, "%s\n", QJsonDocument(times).toJson(QJsonDocument::Compact).constData());
            QCoreApplication::quit();
        } else
            window->update();
    }
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (!window && event->type() == QEvent::Show && (window = qobject_cast<QQuickWindow *>(obj))) {
            checkMotionMode(window);
            connect(
                window, &QQuickWindow::afterSynchronizing, this,
                [this] { synchronized.store(ready() ? int(stage) : -1); }, Qt::DirectConnection);
            connect(
                window, &QQuickWindow::frameSwapped, this,
                [this] {
                    const auto t = stamp();
                    const int completed = synchronized.exchange(-1);
                    QMetaObject::invokeMethod(
                        this,
                        [this, t, completed] {
                            if (completed == stage && t > began)
                                advance(t);
                        },
                        Qt::QueuedConnection);
                },
                Qt::DirectConnection);
            QTimer::singleShot(90000, this, [this] {
                fprintf(stderr, "action timeout stage=%d focus=%s\n", int(stage),
                        window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName())
                                                  : "none");
                QCoreApplication::exit(2);
            });
        }
        return false;
    }

  public:
    explicit Actions(QObject *app) : QObject(app) { app->installEventFilter(this); }
};
void install() {
    if (qEnvironmentVariableIsSet("ACTION_ROWS")) {
        new Actions(qApp);
        qunsetenv("LD_PRELOAD");
    }
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(install)
