// External observer. Require real tab shortcuts, model signals and a filesystem event.
#include <QAbstractItemModel>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QPointer>
#include <QQuickWindow>
#include <QTest>
#include <QSignalSpy>
#include <QMetaProperty>
#include <memory>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

namespace {
[[noreturn]] void fail(const char *reason) {
    std::fprintf(stderr, "tab probe: %s\n", reason);
    std::fflush(stderr);
    std::_Exit(2);
}
class Tabs final : public QObject {
    QPointer<QQuickWindow> window;
    int step = 0;
    int resets = 0, removed = 0, inserted = 0;
    QTimer poll;
    std::unique_ptr<QSignalSpy> transitions, applied;
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (!window && event->type() == QEvent::Show && (window = qobject_cast<QQuickWindow*>(obj)))
            poll.start(20);
        return false;
    }
    void advance() {
        if (!window || !window->isActive()) return;
        auto model = qobject_cast<QAbstractItemModel*>(window->property("folder").value<QObject*>());
        if (!model || model->property("busy").toBool() || model->property("refreshing").toBool()
            || !model->property("watching").toBool()) return;
        const int index = window->property("activeTab").toInt();
        const int selected = model->property("selectedCount").toInt();
        const int count = model->rowCount();
        switch (step) {
        case 0:
            if (count != 32 || selected || index) return;
            connect(model, &QAbstractItemModel::modelReset, this, [this]{ ++resets; });
            connect(model, &QAbstractItemModel::rowsRemoved, this,
                    [this](const QModelIndex &, int a, int b){ removed += b-a+1; });
            connect(model, &QAbstractItemModel::rowsInserted, this,
                    [this](const QModelIndex &, int a, int b){ inserted += b-a+1; });
            ++step;
            QTest::keyClick(window.data(), Qt::Key_T, Qt::ControlModifier);
            break;
        case 1: {
            if (index != 1) return;
            if (selected || count != 32 || resets || inserted || removed
                || model->property("canBack").toBool() || model->property("canForward").toBool())
                fail("fresh tab rebuilt or inherited state");
            QFile added(QDir::home().filePath("added-by-watcher"));
            if (!added.open(QIODevice::NewOnly | QIODevice::WriteOnly)) fail("watch fixture");
            ++step;
            break;
        }
        case 2:
            if (count != 33) return;
            if (resets || removed || inserted != 1) fail("watch did not publish one insertion");
            if (!QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0)))
                fail("cannot select row");
            ++step;
            break;
        case 3:
            if (selected != 1) return;
            ++step;
            QTest::keyClick(window.data(), Qt::Key_T, Qt::ControlModifier);
            break;
        case 4:
            if (index != 2 || count != 33) return;
            if (selected || removed != 33 || inserted != 34) fail("selected tab fallback");
            ++step;
            QTest::keyClick(window.data(), Qt::Key_W, Qt::ControlModifier);
            break;
        case 5:
            if (index != 1 || count != 33 || selected != 1) return;
            ++step;
            QTest::keyClick(window.data(), Qt::Key_W, Qt::ControlModifier);
            break;
        case 6: {
            if (index != 0 || count != 33) return;
            if (selected) fail("selection leaked to original tab");
            // Admit an automatic read and switch before Qt can deliver its
            // result. A new unfiltered tab should consume that one read.
            const auto *meta = model->metaObject();
            const auto property = meta->property(meta->indexOfProperty("refreshing"));
            transitions = std::make_unique<QSignalSpy>(model, property.notifySignal());
            applied = std::make_unique<QSignalSpy>(model, SIGNAL(refreshApplied()));
            resets = removed = inserted = 0;
            if (!transitions->isValid() || !applied->isValid()
                || !QMetaObject::invokeMethod(model, "refresh")
                || !property.read(model).toBool()) fail("refresh not admitted");
            ++step;
            if (!QMetaObject::invokeMethod(window.data(), "openNewTab", Qt::DirectConnection,
                                           Q_ARG(QVariant, model->property("location")))
                || window->property("activeTab").toInt() != 1 || !property.read(model).toBool()
                || transitions->size() != 1) fail("tab missed in-flight refresh");
            break;
        }
        case 7:
            if (index != 1 || count != 33 || selected || resets || removed || inserted
                || transitions->size() != 2 || applied->size() != 1)
                fail("reused tab discarded refresh or repeated the scan");
            poll.stop();
            puts("PASS same-folder tab kept 32 rows, received one insertion and isolated selection");
            QCoreApplication::quit();
        }
    }
public:
    explicit Tabs(QObject *app):QObject(app) {
        app->installEventFilter(this);
        connect(&poll,&QTimer::timeout,this,[this]{ advance(); });
        QTimer::singleShot(20000,this,[this]{ std::fprintf(stderr, "step %d: ", step); fail("tab lifecycle stalled"); });
    }
};
void install() {
    if (qEnvironmentVariableIsSet("HICS_TAB_PROBE")) {
        qunsetenv("LD_PRELOAD");
        new Tabs(qApp);
    }
}
}
Q_COREAPP_STARTUP_FUNCTION(install)
