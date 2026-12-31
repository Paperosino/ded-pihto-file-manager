#include <QGuiApplication>
#include <QKeyEvent>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion
        Window {
            id: root
            width: 400; height: 200; visible: true
            property int mode: 0
            property int commands: 0
            property bool opened: false
            property bool moving: position.active || path.running
            property bool fading: alpha.active
            property real progress: position.value
            MotionHost {
                id: host
                anchors.fill: parent
                policy: root.mode === 0 ? MotionPolicy.Full
                      : root.mode === 1 ? MotionPolicy.Reduced : MotionPolicy.Off
                Component.onCompleted: {
                    track(position)
                    track(alpha)
                    trackGroup(path)
                }
                MotionScalar { id: position; target: root.opened ? 1 : 0 }
                MotionOpacity { id: alpha; target: root.opened ? 1 : 0 }
                MotionGroup { id: path }
                Rectangle {
                    width: 40; height: 40
                    opacity: alpha.value
                    transform: MotionOffset { channel: position; travel: Qt.point(100, 0) }
                }
            }
            TextInput {
                id: input
                objectName: "editor"
                text: "draft"
                focus: true
                Keys.onReturnPressed: (event) => {
                    event.accepted = true
                    root.commands++
                    root.opened = !root.opened
                    path.retargetPath(Qt.rect(0,0,20,20), root.opened
                        ? Qt.rect(80,40,90,90) : Qt.rect(0,0,20,20))
                }
            }
        }
    )", QUrl());
    std::unique_ptr<QQuickWindow> window(qobject_cast<QQuickWindow *>(example.create()));
    if (!window) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    window->requestActivate();
    app.processEvents();
    auto *input = window->findChild<QQuickItem *>("editor");
    if (!input)
        return 2;
    input->forceActiveFocus();
    input->setProperty("cursorPosition", 2);
    int commands = 0;
    auto check = [&] {
        return !warned && window->activeFocusItem() == input && input->hasActiveFocus()
            && input->property("text").toString() == "draft" && input->property("cursorPosition").toInt() == 2
            && window->property("commands").toInt() == commands
            && window->property("opened").toBool() == bool(commands % 2);
    };
    for (int mode : {0, 1, 2}) {
        window->setProperty("mode", mode);
        for (auto key : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent event(key, Qt::Key_Return, Qt::NoModifier);
            QCoreApplication::sendEvent(window.get(), &event);
        }
        ++commands;
        if (!check() || window->property("moving").toBool() != (mode == 0)
            || window->property("fading").toBool() != (mode != 2))
            return 3 + mode;
        window->setProperty("mode", mode == 0 ? 1 : 2);
        if (!check() || window->property("moving").toBool() || window->property("fading").toBool()
            || window->property("progress").toDouble() != commands % 2)
            return 6 + mode;
        qInfo() << "mode" << mode << "commands" << commands << "focus editor cursor 2";
    }
}
