#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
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
        import QtQuick.Layouts
        import Hics.Motion 1.0
        Window {
            id: win
            width: 500; height: 220; visible: true
            property bool forward: false
            MotionHost {
                anchors.fill: parent
                Component.onCompleted: track(spring)
                MotionScalar {
                    id: spring
                    objectName: "spring"
                    target: win.forward ? 1 : 0
                }
                RowLayout {
                    anchors.fill: parent
                    spacing: 0
                    Item { Layout.preferredWidth: 40 }
                    Item {
                        id: slot
                        objectName: "slot"
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Rectangle {
                            id: marker
                            objectName: "marker"
                            width: slot.width / 4
                            height: 20
                            anchors.left: parent.left
                            anchors.top: parent.top
                            transform: MotionOffset {
                                channel: spring
                                travel: Qt.point(slot.width - marker.width, slot.height - marker.height)
                            }
                        }
                    }
                }
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> object(example.create());
    auto *win = qobject_cast<QQuickWindow *>(object.get());
    if (!win)
        return 1;
    auto *slot = win->findChild<QQuickItem *>("slot");
    auto *marker = win->findChild<QQuickItem *>("marker");
    auto *spring = win->findChild<QObject *>("spring");
    if (!slot || !marker || !spring)
        return 2;
    int phase = 0;
    QObject::connect(win, &QQuickWindow::afterAnimating, win, [&] {
        if (warned)
            return app.exit(3);
        if (slot->width() != win->width() - 40 || slot->height() != win->height())
            return; // Wait for the layout polish following a resize.
        const double t = spring->property("value").toDouble();
        const auto p = marker->mapToScene(QPointF{});
        if (slot->x() != 40 || marker->x() || marker->y() || marker->width() != slot->width()/4 ||
            qAbs(p.x() - (40 + 0.75 * (win->width()-40) * t)) > 0.01 ||
            qAbs(p.y() - (win->height()-20) * t) > 0.01)
            return app.exit(4);
        const bool active = spring->property("active").toBool();
        if (phase == 0 && active && t > 0.1 && t < 0.8) {
            ++phase;
            win->resize(760, 300);
        } else if (phase == 1 && active && win->width() == 760) {
            ++phase;
            win->setProperty("forward", false);
        } else if (phase == 2 && active && t > 0 && t < 0.25) {
            ++phase;
            win->resize(360, 140);
        } else if (phase == 3 && win->width() == 360 && !active && t == 0) {
            ++phase;
            win->setProperty("forward", true);
        } else if (phase == 4 && !active && t == 1) {
            qInfo() << "layout preserved" << slot->size() << p;
            app.exit(0);
        }
    });
    win->setProperty("forward", true);
    QTimer::singleShot(5000, &app, [&] { qCritical() << "phase" << phase; app.exit(5); });
    return app.exec();
}
