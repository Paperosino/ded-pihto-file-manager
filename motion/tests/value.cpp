#include "host.h"
#include "value.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <cmath>
#include <memory>

class ValueHost : public MotionHost {
    Q_OBJECT
public:
    using MotionHost::MotionHost;
    Time now{};
    Time readTime() const override { return now; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<ValueHost>("Test.Clock", 1, 0, "ValueHost");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        import Test.Clock
        Window {
            id: root
            width: 240; height: 100; visible: true
            property real goal: 0
            property int preset: MotionProfile.Compact
            property bool moving: bound.running && manual.running
            ValueHost {
                id: host
                theme: MotionTheme { frequencies: ({compact: 36}) }
                Component.onCompleted: {
                    track(bound)
                    track(manual)
                }
                MotionValue {
                    id: bound
                    objectName: "bound"
                    profile: root.preset
                    target: root.goal
                }
                MotionValue {
                    id: manual
                    objectName: "manual"
                    profile: root.preset
                }
            }
            function command(v: real): void {
                goal = v
                manual.retarget(v)
            }
            function jump(): void { manual.snap(0.5001) }
            function finish(): void { manual.settle() }
        }
    )", QUrl());
    std::unique_ptr<QQuickWindow> window(qobject_cast<QQuickWindow *>(example.create()));
    if (!window) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    auto *host = window->findChild<ValueHost *>();
    auto *a = window->findChild<MotionValue *>("bound");
    auto *b = window->findChild<MotionValue *>("manual");
    if (!host || !a || !b || !host->attached() || warned)
        return 2;
    for (const char *name : {"value", "velocity", "running", "requestId"}) {
        const auto property = a->metaObject()->property(a->metaObject()->indexOfProperty(name));
        if (!property.isReadable() || property.isWritable() || !property.hasNotifySignal())
            return 3;
    }
    auto command = [&](double value) {
        return QMetaObject::invokeMethod(window.get(), "command", Q_ARG(double, value));
    };
    if (!command(1) || a->frequency() != 36 || !window->property("moving").toBool()
        || a->requestId().isEmpty() || a->requestId() == b->requestId())
        return 4;
    for (int ms = 1; ms <= 800; ++ms) {
        host->now = hics::motion::Clock::time_point(std::chrono::milliseconds(ms));
        if (ms == 40) {
            const auto id = b->requestId();
            if (!command(1) || id != b->requestId())
                return 5;
        }
        if (ms == 80 && !command(0))
            return 6;
        if (ms == 115) {
            window->setProperty("preset", int(MotionProfile::Expansive));
            if (a->frequency() != 20 || b->frequency() != 20)
                return 7;
        }
        if (ms == 160 && !command(0.5))
            return 8;
        if (!QMetaObject::invokeMethod(window.get(), "afterAnimating", Qt::DirectConnection)
            || a->value() != b->value() || a->velocity() != b->velocity()
            || a->active() != b->active() || a->target() != b->target()
            || a->active() != window->property("moving").toBool())
            return 9;
        if (ms == 30 && std::abs(a->value() - (1 - 2.08 * std::exp(-1.08))) > 1e-12)
            return 10;
    }
    if (b->active() || b->value() != 0.5 || b->velocity() || host->completedCount() != "6")
        return 11;
    if (!QMetaObject::invokeMethod(window.get(), "jump") || b->value() != 0.5001
        || b->active() || b->velocity() || host->outcome(b->requestId()) != "Skipped")
        return 12;
    const auto exact = b->requestId();
    b->snap(-2);
    if (b->requestId() != exact || b->value() != 0.5001)
        return 13;
    b->retarget(0.8);
    const auto prior = b->requestId();
    b->snap(0.3);
    if (host->outcome(prior) != "Superseded" || b->value() != 0.3 || b->active())
        return 14;
    b->retarget(1);
    if (!QMetaObject::invokeMethod(window.get(), "finish") || b->value() != 1 || b->velocity()
        || b->active() || host->outcome(b->requestId()) != "Settled")
        return 15;
    b->settle();
    if (host->issuedCount() != "10" || host->completedCount() != "10" || warned)
        return 16;
    qInfo() << "PASS 800 equal samples, retarget snap settle, 10 receipts";
}
#include "value.moc"
