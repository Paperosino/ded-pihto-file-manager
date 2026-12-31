#include "host.h"
#include <QFile>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <array>
#include <atomic>
#include <memory>

static qint64 rssKiB() {
    QFile status("/proc/self/status");
    if (status.open(QIODevice::ReadOnly)) {
        for (const auto &line : status.readAll().split('\n'))
            if (line.startsWith("VmRSS:"))
                return line.simplified().split(' ').value(1).toLongLong();
    }
    return -1;
}

struct Pixels {
    static inline std::atomic_int live{0};
    std::array<QRgb, 64 * 64> data;
    static QImage allocate(int cycle) {
        auto buffer = new Pixels;
        ++live;
        buffer->data.fill(qRgb(cycle % 256, 100, 160));
        return QImage(reinterpret_cast<uchar *>(buffer->data.data()), 64, 64,
                      QImage::Format_RGB32, [](void *ptr) {
                          delete static_cast<Pixels *>(ptr);
                          --live;
                      }, buffer);
    }
};

#define REQUIRE(test) do { if (!(test)) { qCritical() << cycle << #test << Pixels::live.load(); return 1; } } while (false)

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    int cycle = 0;
    REQUIRE(argc == 2);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&] { warned = true; });
    QQmlComponent component(&engine);
    component.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        MotionMorph {
            sourceRect: Qt.rect(4,4,32,32)
            targetRect: Qt.rect(12,12,120,100)
            contentMode: MotionMorph.Contain
        }
    )", QUrl());
    if (component.isError())
        qCritical() << component.errorString();
    REQUIRE(component.isReady());
    QQuickWindow windows[2];
    for (auto &window : windows) {
        window.resize(160, 140);
        window.show();
        REQUIRE(QTest::qWaitForWindowExposed(&window));
    }
    QQmlComponent stage(&engine);
    stage.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        MotionHost { readonly property var currentWindow: Window.window }
    )", QUrl());
    std::unique_ptr<QObject> owner(stage.create());
    REQUIRE(qobject_cast<MotionHost *>(owner.get()));
    auto &host = *static_cast<MotionHost *>(owner.get());
    host.setSize({160, 140});
    host.setParentItem(windows[0].contentItem());
    QList<QString> recent;
    quint64 receipts = 0;
    bool exceeded = false;
    QObject::connect(&host, &MotionHost::requestFinished, &host, [&](QString id, QString) {
        ++receipts;
        recent.append(id);
        if (recent.size() > 256 && !host.outcome(recent.takeFirst()).isEmpty())
            exceeded = true;
    });
    REQUIRE(host.property("currentWindow").value<QObject *>() == &windows[0]);
    const auto baseline = host.findChildren<QObject *>().size();
    qInfo() << "cycles" << cycle << "rssKiB" << rssKiB();
    for (cycle = 1; cycle <= 1000; ++cycle) {
        auto before = receipts;
        std::unique_ptr<QObject> object(component.createWithInitialProperties({
            {"host", QVariant::fromValue(&host)}, {"motionKey", QString::number(cycle)},
            {"image", Pixels::allocate(cycle)}}));
        auto item = qobject_cast<QQuickItem *>(object.get());
        REQUIRE(item);
        item->setParentItem(&host);
        REQUIRE(item->setProperty("expanded", true));
        REQUIRE(host.activeCount() > 0 && item->property("running").toBool());
        auto layer = host.visualLayer();
        REQUIRE(layer->childItems().size() == 1);
        QPointer<QQuickItem> proxy = layer->childItems().first();
        REQUIRE(proxy->isVisible() && Pixels::live == 1);
        auto &from = windows[(cycle - 1) % 2];
        auto &to = windows[cycle % 2];
        REQUIRE(host.window() == &from);
        REQUIRE(!from.grabWindow().isNull());
        if (cycle % 2)
            host.finishVisuals();
        REQUIRE(item->setProperty("expanded", false));
        host.setParentItem(to.contentItem());
        REQUIRE(host.window() == &to && layer->window() == &to);
        REQUIRE(host.attached() && host.property("currentWindow").value<QObject *>() == &to);
        QPointer<QObject> guard = item;
        object.reset();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        QCoreApplication::processEvents();
        REQUIRE(!guard && !proxy && layer->childItems().isEmpty());
        REQUIRE(host.activeCount() == 0 && host.issuedCount() == host.completedCount());
        REQUIRE(receipts > before && receipts == host.completedCount().toULongLong());
        REQUIRE(!exceeded && !warned && !Pixels::live);
        REQUIRE(host.findChildren<QObject *>().size() == baseline);
        if (cycle % 100 == 0)
            qInfo() << "cycles" << cycle << "rssKiB" << rssKiB() << "receipts" << receipts;
    }
    host.setParentItem(nullptr);
    REQUIRE(!host.attached());
    for (auto &window : windows) {
        std::unique_ptr<QObject> replacement(stage.create());
        auto probe = qobject_cast<MotionHost *>(replacement.get());
        REQUIRE(probe);
        probe->setParentItem(window.contentItem());
        REQUIRE(probe->attached() && !warned);
    }
    REQUIRE(recent.size() == 256);
    for (const auto &id : recent)
        REQUIRE(!host.outcome(id).isEmpty());
    return 0;
}
