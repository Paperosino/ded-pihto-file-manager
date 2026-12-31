#include <hics/motion/spring.h>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <memory>
#include <type_traits>

using namespace hics::motion;
static_assert(std::is_same_v<Clock, std::chrono::steady_clock>);
static_assert(int(Step::idle) == 0 && int(Step::running) == 1 && int(Step::settled) == 2
              && int(Step::backward) == 3 && int(Step::invalid) == 4);
static_assert(std::is_same_v<decltype(State::value), double>);
static_assert(std::is_same_v<decltype(State::velocity), double>);
static_assert(std::is_same_v<decltype(&Spring::advance), Step (Spring::*)(Clock::time_point)>);
static_assert(std::is_same_v<decltype(&Spring::retarget), Step (Spring::*)(Clock::time_point, double)>);
static_assert(std::is_same_v<decltype(&Spring::state), State (Spring::*)() const>);
static_assert(std::is_same_v<decltype(&Spring::target), double (Spring::*)() const>);
static_assert(std::is_same_v<decltype(&Spring::active), bool (Spring::*)() const>);

static bool property(QObject *owner, const char *name, int type, bool writable, const char *notify) {
    auto meta = owner->metaObject();
    auto p = meta->property(meta->indexOfProperty(name));
    return p.isValid() && p.typeId() == type && p.isReadable() && p.isWritable() == writable
        && p.notifySignal().methodSignature() == notify;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QFile file(TOKENS);
    if (!file.open(QIODevice::ReadOnly))
        return 1;
    auto tokens = QJsonDocument::fromJson(file.readAll()).object();
    auto omega = tokens["omega"].toObject();
    if (tokens["schema"] != 1 || omega["feedback"] != 48 || omega["compact"] != 34
        || omega["spatial"] != 25 || omega["expansive"] != 20 || omega["settle"] != 30)
        return 2;
    Clock::time_point start{};
    Spring a(start), b(start, omega["spatial"].toDouble());
    if (a.active() || b.retarget(start, 1) != Step::running ||
        b.advance(start + std::chrono::milliseconds(10)) != Step::running || b.state().value <= 0)
        return 3;
    QQmlEngine engine;
    engine.addImportPath(IMPORTS);
    QQmlComponent example(&engine, QUrl::fromLocalFile(app.applicationDirPath() + "/Contract.qml"));
    std::unique_ptr<QObject> host(example.create());
    if (!host) {
        qCritical().noquote() << example.errorString();
        return 4;
    }
    if (!qobject_cast<QQuickItem *>(host.get()) || !host->property("registered").toBool()
        || !property(host.get(), "attached", QMetaType::Bool, false, "attachedChanged()")
        || host->metaObject()->indexOfMethod("track(MotionScalar*)") < 0
        || !host->property("fullDefined").toBool()
        || host->property("fullMode").toInt() != 0 || host->property("reducedMode").toInt() != 1
        || host->property("offMode").toInt() != 2)
        return 5;
    auto *channel = host->findChild<QObject *>("channel");
    if (!channel || !property(channel, "target", QMetaType::Double, true, "targetChanged()")
        || !property(channel, "value", QMetaType::Double, false, "sampled()")
        || !property(channel, "velocity", QMetaType::Double, false, "sampled()")
        || !property(channel, "active", QMetaType::Bool, false, "sampled()")
        || channel->metaObject()->indexOfMethod("sample()") < 0)
        return 6;
    qInfo() << "PASS Motion public contract 1.0";
}
