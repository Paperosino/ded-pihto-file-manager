#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTimer>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            width: 300; height: 100; visible: true
            property bool stale: false
            property string results: ""
            property bool lateText: false
            property bool seenNew: false
            readonly property var frame: group.snapshot
            readonly property bool moving: group.running
            MotionHost {
                id: host
                anchors.fill: parent
                Component.onCompleted: trackGroup(group)
                MotionGroup {
                    id: group
                    onChanged: {
                        const f = snapshot
                        if (f.requestId !== requestId || f.caption === "old"
                            || f.geometry !== f.mask || f.geometry !== f.background || f.geometry !== f.actions)
                            win.stale = true
                        if (requestId === "3" && f.geometry === 1 && f.text < 1 && running)
                            win.lateText = true
                    }
                    onFinished: (id, result) => win.results += id + result
                }
                Rectangle {
                    width: 250 * win.frame.geometry
                    height: 80
                    clip: true
                    radius: 32 * win.frame.mask
                    opacity: win.frame.background
                    Text {
                        id: captionLabel
                        text: win.frame.caption
                        opacity: win.frame.text
                        onTextChanged: {
                            if (captionLabel.text === "old") win.stale = true
                            if (captionLabel.text === "new") win.seenNew = true
                        }
                    }
                    Rectangle { y: 40; width: 20; height: 20; opacity: win.frame.actions }
                }
            }
            Component { id: optionalLabel; Text {} }
            property var previous
            function command(n: int): void {
                if (n === 4 || n === 5) {
                    const g = n === 4 ? 1 : 0
                    const ticket = group.retarget({geometry:g, mask:g, background:g, text:1, actions:g},
                                                  n === 4 ? "cancel" : "optional", 5000)
                    const label = optionalLabel.createObject(win.contentItem)
                    if (group.watchOptional("3", "text", label)
                        || group.watchOptional(ticket, "geometry", label)
                        || !group.watchOptional(ticket, "text", label))
                        win.stale = true
                    if (n === 4) {
                        previous = label
                        group.cancel()
                        group.cancel()
                    } else {
                        if (group.snapshot.text !== 0 || !group.running) win.stale = true
                        previous.destroy()
                        label.destroy()
                    }
                    return
                }
                const v = n === 2 ? 0 : 1
                group.retarget({geometry:v, mask:v, background:v, text:v, actions:v},
                               n === 3 ? "new" : "old", n === 3 ? 500 : 300)
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> root(example.create());
    if (!root) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    auto command = [&](int n) {
        return QMetaObject::invokeMethod(root.get(), "command", Q_ARG(int, n));
    };
    if (!command(1))
        return 2;
    const auto frame = [&] { return root->property("frame").toMap(); };
    const auto start = frame().value("timeNs").toLongLong();
    int phase = 1;
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, &app, [&] {
        const auto f = frame();
        const auto elapsed = (f.value("timeNs").toLongLong() - start) / 1000000;
        if (root->property("stale").toBool() || f.value("requestId").toString() != QString::number(phase))
            return app.exit(3);
        if (phase == 1 && elapsed >= 150) {
            if (elapsed >= 250 || f.value("geometry").toDouble() <= 0 ||
                f.value("text").toDouble() != 0 || !command(++phase))
                return app.exit(4);
            qInfo() << "reverse at" << elapsed << "ms";
        } else if (phase == 2 && !root->property("moving").toBool()) {
            if (elapsed <= 300 || f.value("geometry").toDouble() || f.value("text").toDouble()
                || !command(++phase))
                return app.exit(5);
        } else if (phase == 3 && !root->property("moving").toBool()) {
            if (!root->property("lateText").toBool() || !root->property("seenNew").toBool()
                || f.value("text").toDouble() != 1 || f.value("geometry").toDouble() != 1
                || root->property("results").toString() != "1Superseded2Settled3Settled")
                return app.exit(6);
            qInfo() << "PASS coherent channels, no stale caption, delayed text completed last";
            if (!command(++phase) || root->property("moving").toBool()
                || root->property("results").toString() != "1Superseded2Settled3Settled4Cancelled"
                || !command(++phase))
                return app.exit(8);
        } else if (phase == 5 && !root->property("moving").toBool()) {
            if (f.value("geometry").toDouble() != 0 || f.value("text").toDouble() != 0 || !f.value("caption").toString().isEmpty()
                || root->property("results").toString() != "1Superseded2Settled3Settled4Cancelled5Settled")
                return app.exit(9);
            qInfo() << "PASS single cancel and deletion of delayed optional text";
            app.quit();
        }
    });
    observe.start(5);
    QTimer::singleShot(5000, &app, [&] { app.exit(7); });
    return app.exec();
}
