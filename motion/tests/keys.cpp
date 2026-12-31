#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QTemporaryDir>
#include <QTimer>
#include <memory>
#include <sys/stat.h>
#include <unistd.h>

static QString identity(const QString &path) {
    struct stat s{};
    if (::stat(QFile::encodeName(path).constData(), &s))
        return {};
    return QString::number(s.st_dev) + ":" + QString::number(s.st_ino);
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QTemporaryDir tmp;
    QDir dir(tmp.path());
    if (!tmp.isValid() || !dir.mkdir("left") || !dir.mkdir("right"))
        return 1;
    const auto left = dir.filePath("left/report.txt");
    const auto right = dir.filePath("right/report.txt");
    QFile file(left);
    if (!file.open(QIODevice::NewOnly | QIODevice::WriteOnly))
        return 2;
    file.close();
    if (::link(QFile::encodeName(left), QFile::encodeName(right)) ||
        identity(left).isEmpty() || identity(left) != identity(right))
        return 3;
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            required property string leftId
            required property string rightId
            required property string objectId
            property bool valid: false
            width: 240; height: 100; visible: true
            MotionHost { id: host; anchors.fill: parent }
            MotionScalar { id: a }
            MotionScalar { id: b }
            MotionScalar { id: scoped }
            MotionScalar { id: replaced }
            MotionScalar { id: opacityChannel }
            MotionScalar { id: sibling }
            MotionScalar { id: duplicate }
            Rectangle { id: first; x: a.value * 100; width: 20; height: 20 }
            Rectangle { id: second; x: b.value * 100; y: 30; width: 20; height: 20 }
            readonly property real firstX: first.x
            readonly property real secondX: second.x
            readonly property bool moving: a.active || b.active
            Component.onCompleted: {
                const g = "9007199254740992"
                const newer = "9007199254740993"
                valid = host.trackKeyed(a, "list", leftId, objectId, g, "x")
                    && host.trackKeyed(b, "list", rightId, objectId, g, "x")
                    && host.trackKeyed(a, "list", leftId, objectId, g, "x")
                    && !host.trackKeyed(duplicate, "list", leftId, objectId, g, "x")
                    && !host.trackKeyed(duplicate, "list", "", "report.txt", g, "x")
                    && !host.trackKeyed(a, "other", leftId, objectId, g, "x")
                    && host.trackKeyed(scoped, "other", leftId, objectId, g, "x")
                    && host.trackKeyed(replaced, "list", leftId, objectId, newer, "x")
                    && host.trackKeyed(opacityChannel, "list", leftId, objectId, g, "opacity")
                    && host.trackKeyed(sibling, "list", leftId, "another", g, "x")
                    && host.lookup("list", leftId, objectId, newer, "x") === replaced
                    && host.lookup("list", leftId, objectId, g, "x") === a
                    && host.lookup("list", rightId, objectId, g, "x") === b
                    && host.lookup("list", leftId, objectId, g, "missing") === null
                if (valid) {
                    host.lookup("list", rightId, objectId, g, "x").target = 0.25
                    host.lookup("list", leftId, objectId, g, "x").target = 1
                }
            }
        }
    )", QUrl());
    auto create = [&] {
        return std::unique_ptr<QObject>(example.createWithInitialProperties({
            {"leftId", identity(dir.filePath("left"))},
            {"rightId", identity(dir.filePath("right"))}, {"objectId", identity(left)}}));
    };
    auto one = create(), two = create();
    if (!one || !two || !one->property("valid").toBool() || !two->property("valid").toBool()) {
        qCritical().noquote() << example.errorString();
        return 4;
    }
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, &app, [&, progressed = false]() mutable {
        bool moving = false;
        for (auto *w : {one.get(), two.get()}) {
            const double x = w->property("firstX").toDouble();
            const double y = w->property("secondX").toDouble();
            if (w->property("moving").toBool()) {
                moving = true;
                progressed |= x > y && y > 0 && x < 100;
            } else if (x != 100 || y != 25) {
                return app.exit(5);
            }
        }
        if (!moving)
            app.exit(progressed ? 0 : 6);
    });
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] { app.exit(7); });
    return app.exec();
}
