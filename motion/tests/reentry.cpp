#include "host.h"
#include <QGuiApplication>
#include <QQuickWindow>
#include <memory>

class TestHost : public MotionHost {
public:
    using MotionHost::componentComplete;
};

static QVariantMap target(double value) {
    return {{"geometry", value}, {"mask", value}, {"background", value},
            {"text", value}, {"actions", value}};
}

static bool frame(bool removeHost) {
    QQuickWindow window;
    window.show();
    auto host = std::make_unique<TestHost>();
    host->setParentItem(window.contentItem());
    host->componentComplete();
    MotionGroup first;
    auto second = std::make_unique<MotionGroup>();
    if (!host->attached() || !host->trackGroup(&first) || !host->trackGroup(second.get()))
        return false;
    QStringList events, finished;
    bool committed = false;
    QObject::connect(&first, &MotionGroup::finished, &window,
                     [&](QString id, QString result) {
        finished.append(id + result);
        if (id == "1" && !removeHost) {
            second.reset();
            first.retarget(target(1), "reopened", 0);
        }
    });
    QObject::connect(host.get(), &MotionHost::requestFinished, &window,
                     [&](QString id, QString result) {
        events.append(id + result);
        if (id == "1") {
            committed = !first.running() && !second->running() &&
                first.snapshot()["timeNs"] == second->snapshot()["timeNs"] &&
                host->outcome("2") == "Settled";
            if (removeHost) {
                first.retarget(target(1), "again", 0);
                host.reset();
            }
        }
    });
    first.retarget(target(0), "", 0);
    second->retarget(target(0), "", 0);
    if (!QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection) || !committed)
        return false;
    if (removeHost)
        return !host && events == QStringList{"1Settled", "2Settled", "3Disposed"} &&
               finished == QStringList{"1Settled"};
    if (!first.running() || first.requestId() != "3" || second)
        return false;
    first.cancel();
    first.cancel();
    return events == QStringList{"1Settled", "2Settled", "3Cancelled"} &&
           finished == QStringList{"1Settled", "3Cancelled"};
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    if (!frame(false))
        return 1;
    if (!frame(true))
        return 2;
    auto host = std::make_unique<MotionHost>();
    auto channel = std::make_unique<MotionScalar>();
    if (!host->track(channel.get()))
        return 3;
    QStringList events;
    int depth = 0, maximum = 0;
    QObject::connect(host.get(), &MotionHost::requestFinished, &app,
                     [&](QString id, QString result) {
        maximum = qMax(maximum, ++depth);
        events.append(id + result);
        if (id == "1") {
            channel->setTarget(0.25);
            channel.reset();
        }
        --depth;
    });
    channel->setTarget(1);
    channel->setTarget(0.5);
    if (maximum != 1 || channel || events != QStringList{"1Superseded", "2Superseded", "3Disposed"})
        return 4;
    qInfo() << "PASS committed frame, reopen, delete sibling/host/channel, no duplicates";
}
