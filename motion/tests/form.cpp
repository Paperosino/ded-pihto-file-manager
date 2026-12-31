#include <QAccessible>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QAccessible::setActive(true);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 480
            property bool validate: false
            property bool off: false
            MotionHost {
                id: stage
                anchors.fill: parent
                policy: win.off ? MotionPolicy.Off : MotionPolicy.Full
            }
            MotionFormSection {
                id: form
                host: stage; objectName: "form"; title: "Location"
                textColor: "black"; errorColor: "red"
                errorText: win.validate && !editor.acceptableInput
                    ? "Use a value <100 and at least 10. This message wraps." : ""
                TextInput {
                    id: editor; objectName: "editor"
                    width: parent.width; height: 36
                    validator: IntValidator { bottom: 10; top: 99 }
                    text: "12345"; focus: true
                }
                details: [
                    TextInput { objectName: "extra"; width: parent.width; height: 92 }
                ]
            }
            Rectangle { objectName: "next"; y: form.height; height: 20; width: 40 }
        }
    )", QUrl());
    std::unique_ptr<QObject> window(example.create());
    if (!window) { qCritical() << example.errors(); return 1; }
    auto *w = qobject_cast<QQuickWindow *>(window.get());
    auto find = [&](const char *id) { return window->findChild<QQuickItem *>(id); };
    auto *field = find("editor"), *form = find("form"), *message = find("motionFormError");
    auto *extra = find("extra"), *next = find("next");
    if (!w || !field || !form || !message || !extra || !next || !QTest::qWaitForWindowActive(w))
        return 2;
    QTest::keyClick(w, Qt::Key_End);
    for (int i=0;i<3;++i) QTest::keyClick(w, Qt::Key_Left, Qt::ShiftModifier);
    auto intact = [&] {
        return field == find("editor") && field->hasActiveFocus() &&
            field->property("cursorPosition").toInt() == 2 &&
            field->property("selectedText").toString() == "345" && next->y() == form->height();
    };
    if (!intact() || message->isVisible() || extra->isVisible()) return 3;
    auto initial = form->height();
    w->setProperty("validate", true);
    auto *a = QAccessible::queryAccessibleInterface(message);
    if (!a || a->role()!=QAccessible::AlertMessage || !a->text(QAccessible::Name).contains("<100")
        || !message->isVisible() || form->height() <= initial || !intact()) return 4;
    const auto expandedBase = form->height();
    bool lost = false;
    QObject guard;
    QObject::connect(w, &QQuickWindow::afterAnimating, &guard, [&]{ lost |= !intact(); });
    form->setProperty("expanded", true);
    if (!QTest::qWaitFor([&]{return form->height()>expandedBase &&
            form->height()<expandedBase+100 && !extra->isEnabled();}, 1500)) return 5;
    form->setWidth(140);
    if (!intact() || message->property("lineCount").toInt() < 2) return 6;
    form->setProperty("expanded", false);
    form->setProperty("expanded", true);
    if (!QTest::qWaitFor([&]{return extra->isEnabled() &&
            extra->mapToItem(form,QPointF(0,extra->height())).y()==form->height();},2000)
        || lost || !intact()) return 7;
    QObject::disconnect(w, nullptr, &guard, nullptr);
    QTest::keyClick(w, Qt::Key_Backspace);
    if (message->isVisible() || !form->property("valid").toBool() ||
        field->property("text").toString()!="12") return 8;
    w->setProperty("off", true);
    form->setProperty("expanded", false);
    if (extra->isVisible() || form->height()!=initial || !field->hasActiveFocus()) return 9;
    return warned ? 10 : 0;
}
