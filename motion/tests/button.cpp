#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTest>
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
        import Hics.Motion 1.0
        Window {
            visible: true; width: 360; height: 180
            property int calls: 0
            MotionHost { id: stage; anchors.fill: parent }
            MotionButton {
                objectName: "button"; host: stage
                x: 16; y: 16; text: "Save"; checkable: true
                errorColor: "#e63874"; focusColor: "#1479ff"
                onClicked: calls++
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> window(example.create());
    if (!window) { qCritical() << example.errors(); return 1; }
    auto *w = qobject_cast<QQuickWindow *>(window.get());
    auto *b = window->findChild<QQuickItem *>("button");
    auto *ring = window->findChild<QQuickItem *>("motionButtonFocus");
    if (!w || !b || !ring || !QTest::qWaitForWindowActive(w)) return 2;
    auto *channel = b->property("feedback").value<QObject *>();
    if (!channel) return 3;
    auto settled = [&](double expected) {
        return QTest::qWaitFor([&] {
            return !channel->property("running").toBool() &&
                qFuzzyCompare(1 + channel->property("value").toDouble(), 1 + expected);
        }, 1500);
    };
    auto calls = [&] { return w->property("calls").toInt(); };
    auto pixels = [&](QRgb rgb) {
        auto image = w->grabWindow();
        for (int y=0;y<image.height();++y)
            for (int x=0;x<image.width();++x)
                if (image.pixel(x,y)==rgb) return true;
        return false;
    };
    QPoint pos(35,35);
    QTest::mouseMove(w,pos);
    if (!settled(0.4) || !b->property("hovered").toBool()) return 4;
    QTest::mousePress(w, Qt::LeftButton, {}, pos);
    if (!settled(1) || !b->property("pressed").toBool()) return 5;
    b->setProperty("available", false);
    QTest::mouseRelease(w, Qt::LeftButton, {}, pos);
    if (!settled(0) || calls() || b->isEnabled() || b->property("checked").toBool()) return 6;
    b->setProperty("available", true);
    QTest::mouseMove(w, QPoint(300,140));
    QTest::keyClick(w, Qt::Key_Tab);
    if (!QTest::qWaitFor([&]{ return b->hasActiveFocus() && ring->isVisible() && pixels(qRgb(20,121,255)); },500)) return 7;
    QTest::keyPress(w, Qt::Key_Space);
    if (!settled(1) || !ring->isVisible()) return 8;
    QTest::keyRelease(w, Qt::Key_Space);
    if (!settled(0) || calls()!=1 || !b->property("checked").toBool() || !ring->isVisible()) return 9;
    b->setProperty("errorText", "Retry");
    if (!QTest::qWaitFor([&]{ return pixels(qRgb(230,56,116)) && ring->isVisible(); },500)) return 10;
    b->setProperty("errorText", "");
    b->setProperty("busyText", "Saving");
    QTest::mouseClick(w, Qt::LeftButton, {}, pos);
    if (b->isEnabled() || !b->property("busy").toBool() || calls()!=1) return 11;
    b->setProperty("busyText", "");
    QTest::keyClick(w, Qt::Key_Tab);
    if (!ring->isVisible() || !b->hasActiveFocus() || !pixels(qRgb(20,121,255))) return 12;
    QTest::keyPress(w, Qt::Key_Space);
    if (!b->property("pressed").toBool()) return 13;
    b->setProperty("available", false);
    b->setProperty("available", true);
    QTest::keyRelease(w, Qt::Key_Space);
    if (calls()!=1 || !b->property("checked").toBool() || b->property("pressed").toBool()) return 14;
    return warned ? 15 : 0;
}
