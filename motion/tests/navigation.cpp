#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  QQmlEngine engine;
  engine.addImportPath(argv[1]);
  bool warned = false;
  QObject::connect(&engine, &QQmlEngine::warnings, &app,
                   [&](const auto &) { warned = true; });
  QQmlComponent example(&engine);
  example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 640; height: 360
            property int completions: 0
            property int created: 0
            MotionHost { id: stage; anchors.fill: parent }
            Component {
                id: page
                TextInput {
                    Component.onCompleted: win.created++
                    text: "draft"
                }
            }
            MotionNavigation {
                id: nav
                objectName: "navigation"
                anchors.fill: parent
                focus: true
                host: stage
                routes: ["A","B","C","D"].map(k => ({key:k,title:k,page:page}))
                onFinished: win.completions++
            }
            function jump(key: string): void { nav.go(key) }
            function path(): string { return nav.history.join("") }
            function cut(): void { nav.routes = nav.routes.slice(0, 2) }
        }
    )",
                  QUrl());
  std::unique_ptr<QObject> window(example.create());
  if (!window) {
    qCritical() << example.errors();
    return 1;
  }
  auto *w = qobject_cast<QQuickWindow *>(window.get());
  auto *nav = w->findChild<QQuickItem *>("navigation");
  if (!nav || !QTest::qWaitForWindowActive(w))
    return 2;
  auto path = [&] {
    QString s;
    QMetaObject::invokeMethod(w, "path", qReturnArg(s));
    return s;
  };
  auto jump = [&](QString key) {
    QMetaObject::invokeMethod(w, "jump", Q_ARG(QString, key));
  };
  auto lookup = [&](const QString &name) {
    auto find = [&](auto &self, QQuickItem *parent) -> QQuickItem * {
      if (!parent->isVisible())
        return nullptr;
      if (parent->objectName() == name)
        return parent;
      for (auto *child : parent->childItems())
        if (auto *hit = self(self, child))
          return hit;
      return nullptr;
    };
    return find(find, nav);
  };
  auto click = [&](const QString &name) {
    auto *button = lookup(name);
    if (!button) {
      qCritical() << "missing" << name << nav->property("mode") << path();
      return;
    }
    QTest::mouseClick(
        w, Qt::LeftButton, {},
        button->mapToScene(button->boundingRect().center()).toPoint());
  };
  auto current = [&] {
    return nav->property("currentPage").value<QQuickItem *>();
  };
  if (!current() || path() != "A") {
    qCritical() << current() << path() << w->property("created")
                << nav->property("currentIndex");
    return 3;
  }
  QPointer<QQuickItem> first = current();
  first->setProperty("text", "preserve");
  auto offset = [&] {
    auto *page = current();
    return page->mapToItem(page->parentItem()->parentItem(), QPointF()).x();
  };
  if (!QTest::qWaitFor([&] { return offset() == 0; }, 2000))
    return 16;
  for (int mode = 0; mode < 4; ++mode) {
    nav->setProperty("mode", mode);
    w->update();
    if (!QTest::qWaitFor(
            [&] {
              if (mode >= 2)
                return mode == 2 || lookup("navigationNext");
              auto *last = lookup("route-D");
              return last && (mode == 0 ? last->y() > 0 : last->x() > 0);
            },
            1500))
      return 15;
    if (mode == 3) {
      nav->setProperty("canAdvance", false);
      click("navigationNext");
      jump("B");
      nav->setProperty("canAdvance", true);
      jump("D");
      if (path() != "A")
        return 4;
    }
    for (auto key : {"B", "C", "D"}) {
      if (mode < 2)
        click(QStringLiteral("route-") + key);
      else if (mode == 2)
        jump(key);
      else
        click("navigationNext");
    }
    jump("D");
    jump("unknown");
    if (path() != "ABCD" || !current() || !current()->isVisible()) {
      qCritical() << mode << path() << current();
      return 5;
    }
    if (!first || first->isVisible() || first->isEnabled() ||
        !QTest::qWaitFor([&] { return offset() > 0 && offset() < 12; }, 1500))
      return 17;
    if (mode == 3) {
      click("navigationNext");
      if (w->property("completions").toInt() != 1)
        return 6;
    }
    click("navigationBack");
    if (path() != "ABC") {
      qCritical() << mode << path()
                  << lookup("navigationBack")->mapToScene(QPointF())
                  << lookup("navigationNext");
      return 7;
    }
    QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
    if (path() != "AB")
      return 8;
    jump("A");
    if (!QTest::qWaitFor([&] { return offset() == 0; }, 2000))
      return 18;
    if (path() != "A" || !first || current() != first ||
        first->property("text") != "preserve" ||
        w->property("created").toInt() != 4)
      return 9;
  }
  jump("B");
  jump("C");
  QMetaObject::invokeMethod(w, "cut");
  if (path() != "AB" || !current())
    return 10;
  if (!QTest::qWaitFor([&] { return offset() == 0; }, 2000))
    return 11;
  return warned ? 12 : 0;
}
