// External observer. Only the resident application's QML launches new windows.
#include <QCoreApplication>
#include <QDir>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QQuickWindow>
#include <QQuickItem>
#include <QSaveFile>
#include <QTimer>
#include <atomic>
#include <chrono>
#include <cstdio>

namespace {
qint64 now() {
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}
class Probe final : public QObject {
    QPointer<QQuickWindow> window;
    std::atomic<qint64> first{0};
    std::atomic<bool> complete{false};
    bool sent = false;
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (window || event->type() != QEvent::Show || !(window = qobject_cast<QQuickWindow*>(obj)))
            return false;
        connect(window, &QQuickWindow::afterSynchronizing, this, [this] {
            auto *folder = window->property("folder").value<QObject*>();
            auto *view = window->findChild<QQuickItem*>("listViewport");
            const int expected = qEnvironmentVariableIntValue("FM_ENTRIES");
            auto *empty = window->findChild<QQuickItem*>("emptyState");
            const bool shown = expected ? view && view->isVisible() && view->property("count").toInt() == expected
                                        : empty && empty->isVisible();
            complete.store(shown && folder && !folder->property("busy").toBool()
                && folder->property("error").toString().isEmpty()
                && folder->property("totalCount").isValid() && folder->property("totalCount").toInt() == expected);
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::frameSwapped, this, [this] {
            const auto time = now();
            if (!first.load()) first.store(time);
            const bool rows = complete.exchange(false);
            QMetaObject::invokeMethod(this, [this,time,rows] {
                if (sent || !window) return;
                auto *folder = window->property("folder").value<QObject*>();
                if (!rows || !window->isActive() || !folder || folder->property("refreshing").toBool()) {
                    window->update();
                    return;
                }
                sent = true;
                const auto session = qEnvironmentVariable("HICS_FM_VIEW_STORE_FILE");
                if (session.isEmpty()) {
                    qputenv("LD_PRELOAD", qgetenv("FM_WINDOW_LIBRARY"));
                    for (int i = 0; i < qEnvironmentVariableIntValue("FM_WINDOWS"); ++i) {
                        qputenv("FM_WINDOW_TRIGGER", QByteArray::number(now()));
                        if (!QMetaObject::invokeMethod(window.data(), "openInNewWindow"))
                            QCoreApplication::exit(3);
                    }
                    qunsetenv("LD_PRELOAD");
                    return;
                }
                const auto pid = QCoreApplication::applicationPid();
                const auto data = QJsonDocument(QJsonObject{
                    {"pid",pid},{"profile",session},{"first",first.load()},{"ready",time},
                    {"trigger",qgetenv("FM_WINDOW_TRIGGER").toLongLong()},
                    {"argv",QCoreApplication::arguments().contains("--new-window")},
                    {"location",folder->property("location").toString()}
                }).toJson(QJsonDocument::Compact);
                QSaveFile out(QDir(qEnvironmentVariable("FM_WINDOW_OUTPUT")).filePath(QString::number(pid)));
                if (!out.open(QIODevice::WriteOnly) || out.write(data)!=data.size() || !out.commit())
                    QCoreApplication::exit(4);
                else QCoreApplication::quit();
            }, Qt::QueuedConnection);
        }, Qt::DirectConnection);
        return false;
    }
public:
    explicit Probe(QObject *app):QObject(app) {
        app->installEventFilter(this);
        QTimer::singleShot(20000, this, []{QCoreApplication::exit(5);});
        if (!qEnvironmentVariableIsSet("HICS_FM_VIEW_STORE_FILE")) {
            auto *stop = new QTimer(this);
            connect(stop,&QTimer::timeout,this,[]{
                if (QFileInfo::exists(QDir::home().filePath(".done"))) QCoreApplication::quit();
            });
            stop->start(40);
        }
    }
};
void install() {
    if (qEnvironmentVariableIsSet("FM_WINDOW_LIBRARY")) {
        qunsetenv("LD_PRELOAD");
        new Probe(qApp);
    }
}
}
Q_COREAPP_STARTUP_FUNCTION(install)
