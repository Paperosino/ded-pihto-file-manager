#include "motion_mode.h"
// External observer. Only the resident application's QML launches new windows.
#include "frame_content.h"
#include <QGuiApplication>
#include <QSGRendererInterface>
#include <QDir>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QPointer>
#include <QSignalSpy>
#include <memory>
#include <QQuickWindow>
#include <QQuickItem>
#include <QSaveFile>
#include <QTimer>
#include <QUrl>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <utility>

namespace {
qint64 now() {
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}
// Both direct callbacks run on the render thread. Only the value returned
// at swap crosses into the queued GUI callback.
struct Frame {
    bool complete = false;
    int listingEdges = -1;
    int refreshEdges = -1;

    constexpr bool ready() const {
        // Cold runs need a completed metadata pass. Preserve excess counts
        // for the Python oracle instead of waiting for a different frame.
        return complete && (refreshEdges == -1 || refreshEdges >= 2);
    }
    constexpr Frame take() { return std::exchange(*this, Frame{}); }
};

static_assert([] {
    Frame next{true, 2, 0};
    const auto early = next.take();
    if (next.ready()) return false;
    next = {true, 2, 2};
    const auto ready = next.take();
    next = {true, 4, 4};
    return !early.ready() && early.refreshEdges == 0 && ready.ready()
        && ready.listingEdges == 2 && ready.refreshEdges == 2 && next.ready();
}());

class Probe final : public QObject {
    QPointer<QQuickWindow> window;
    const QString target = qEnvironmentVariable("FM_WINDOW_TARGET");
    const QString uri = QUrl::fromLocalFile(target).toString(QUrl::FullyEncoded);
    std::atomic<qint64> first{0};
    Frame synchronizedFrame;
    QString renderer;
    std::atomic<bool> detour{false};
    std::unique_ptr<QSignalSpy> listing, refreshing;
    bool sent = false;
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (window || event->type() != QEvent::Show || !(window = qobject_cast<QQuickWindow*>(obj)))
            return false;
        checkMotionMode(window);
        if (qEnvironmentVariableIsSet("FM_COLD_CACHE") && qEnvironmentVariableIsSet("HICS_FM_VIEW_STORE_FILE")) {
            auto *folder = window->property("folder").value<QObject*>();
            if (!folder) qFatal("missing window folder at show");
            auto observe = [folder](const char *name) {
                const auto *meta = folder->metaObject();
                const auto property = meta->property(meta->indexOfProperty(name));
                if (!property.hasNotifySignal() || property.read(folder).toBool())
                    qFatal("missing or already active %s", name);
                auto spy = std::make_unique<QSignalSpy>(folder, property.notifySignal());
                if (!spy->isValid()) qFatal("cannot observe %s", name);
                return spy;
            };
            listing = observe("listingActive");
            refreshing = observe("refreshing");
        }
        connect(window, &QQuickWindow::beforeRendering, this, [this] {
            if (renderer.isEmpty()) renderer = view_probe::renderer();
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::afterSynchronizing, this, [this] {
            auto *folder = window->property("folder").value<QObject*>();
            auto *view = window->findChild<QQuickItem*>("listViewport");
            const int expected = qEnvironmentVariableIntValue("FM_ENTRIES");
            const auto location = folder ? folder->property("location").toString() : QString();
            const bool atTarget = location == target || location == uri;
            if (!location.isEmpty() && !atTarget) detour.store(true);
            synchronizedFrame = {atTarget && view_probe::content(window.data(), folder, view, expected),
                listing ? int(listing->size()) : -1,
                refreshing ? int(refreshing->size()) : -1};
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::frameSwapped, this, [this] {
            const auto time = now();
            if (!first.load()) first.store(time);
            const auto frame = synchronizedFrame.take();
            QMetaObject::invokeMethod(this, [this,time,frame,gl = renderer] {
                if (sent || !window) return;
                auto *folder = window->property("folder").value<QObject*>();
                if (!frame.ready() || !window->isActive() || !folder || folder->property("refreshing").toBool()) {
                    window->update();
                    return;
                }
                sent = true;
                const auto session = qEnvironmentVariable("HICS_FM_VIEW_STORE_FILE");
                if (session.isEmpty()) {
                    if (qEnvironmentVariableIsSet("FM_COLD_CACHE"))
                        qputenv("XDG_CACHE_HOME", qgetenv("FM_COLD_CACHE"));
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
                    {"output",view_probe::output(window.data())},
                    {"platform",QGuiApplication::platformName()}, {"gl_renderer",gl},
                    {"opengl",window->rendererInterface()->graphicsApi() == QSGRendererInterface::OpenGL},
                    {"listing_edges",frame.listingEdges},
                    {"refresh_edges",frame.refreshEdges},
                    {"detour",detour.load()},{"pid",pid},{"profile",session},{"first",first.load()},{"ready",time},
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
