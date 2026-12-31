#include <QGuiApplication>
#include <QMouseEvent>
#include <QQmlComponent>
#include <QQmlEngine>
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
        import QtQuick.Controls.Basic
        import Hics.Motion
        Window {
            id: root
            width: 320; height: 160; visible: true
            property int clicks: 0
            property int intercepted: 0
            property int skipped: 0
            property int notifications: 0
            property bool partial: false
            readonly property int count: host.activeCount
            readonly property var stats: host.frameStats
            Button {
                anchors.fill: parent
                text: "External"
                onClicked: {
                    root.clicks++
                    scalar.target = 1
                    group.retargetPath(Qt.rect(0,0,20,20), Qt.rect(120,50,40,30))
                }
            }
            MotionTheme { id: windowTheme }
            MotionHost {
                id: host
                theme: windowTheme
                anchors.fill: parent
                MotionScalar { id: scalar }
                MotionGroup { id: group }
                Component.onCompleted: {
                    track(scalar)
                    trackGroup(group)
                }
                onActiveCountChanged: root.notifications++
                onRequestFinished: (id, result) => {
                    if (result === "Skipped") {
                        root.skipped++
                        if (scalar.value !== 1 || scalar.active || group.running || host.activeCount !== 0)
                            root.partial = true
                    }
                }
                Rectangle {
                    id: overlay
                    parent: host.visualLayer
                    anchors.fill: parent
                    color: "transparent"
                    MouseArea {
                        anchors.fill: parent
                        onPressed: root.intercepted++
                    }
                }
            }
            function covers(): bool {
                return host.attached && host.theme === windowTheme && overlay.visible
                    && overlay.width === root.width && overlay.height === root.height
                    && overlay.parent === host.visualLayer && host.z >= 0
            }
            function finish(): bool {
                host.finishVisuals()
                host.finishVisuals()
                return !partial && skipped === 2 && count === 0 && notifications === 3
                    && scalar.velocity === 0 && group.snapshot.windowRect.x === 120
                    && host.policy === MotionPolicy.Full && host.completedCount() === "2"
            }
        }
    )", QUrl());
    std::unique_ptr<QQuickWindow> window(qobject_cast<QQuickWindow *>(example.create()));
    if (!window) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    auto verify = [&](const char *method) {
        bool ok = false;
        return QMetaObject::invokeMethod(window.get(), method, Q_RETURN_ARG(bool, ok)) && ok && !warned;
    };
    window->resize(445, 220);
    app.processEvents();
    if (!verify("covers"))
        return 2;
    const QPointF point(400, 180);
    for (auto action : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
        QMouseEvent event(action, point, point, point, Qt::LeftButton,
                          action == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window.get(), &event);
    }
    if (window->property("clicks").toInt() != 1 || window->property("intercepted").toInt() != 0
        || window->property("count").toInt() != 2)
        return 3;
    auto frame = [&] { return QMetaObject::invokeMethod(window.get(), "afterAnimating", Qt::DirectConnection); };
    if (!frame() || !frame())
        return 4;
    const auto stats = window->property("stats").toMap();
    if (stats.value("frames").toInt() != 2 || stats.value("sampledCount").toInt() != 2
        || !verify("finish") || !frame() || stats != window->property("stats").toMap())
        return 5;
    qInfo() << "PASS external button 1 overlay 0 finish 2" << stats;
}
