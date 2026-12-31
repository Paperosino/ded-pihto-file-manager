#include <QDir>
#include <QAbstractItemModel>
#include <QAccessible>
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *field = w->findChild<QQuickItem *>("addressField");
  if (!view || !field)
    std::exit(1);
  auto tabAt = [&](int index) {
    auto *bar = w->findChild<QQuickItem *>("locationTabBar");
    QQmlExpression expr(qmlContext(bar), bar, QString("itemAt(%1)").arg(index));
    return qvariant_cast<QQuickItem *>(expr.evaluate());
  };
  auto wait = [&](auto fn, QString what) {
    if (!QTest::qWaitFor(fn, 4000)) {
      if (auto *tab = tabAt(w->property("activeTab").toInt()))
        fprintf(stderr, "tab %s checked=%d\n",
                qPrintable(tab->property("text").toString()),
                tab->property("checked").toBool());
      fprintf(stderr, "FAIL %s at %s active=%d\n", qPrintable(what),
              qPrintable(view->property("activeLocation").toString()),
              w->property("activeTab").toInt());
      std::exit(1);
    }
  };
  auto eval = [&](QString code) {
    QQmlExpression expr(qmlContext(view), view, code);
    auto v = expr.evaluate();
    if (expr.hasError()) {
      fprintf(stderr, "%s\n", qPrintable(expr.error().toString()));
      std::exit(1);
    }
    return v.toString();
  };
  auto clean = [](QString s) {
    return s.remove(QRegularExpression("[\\x{2066}-\\x{2069}]"));
  };
  auto check = [&](int index, QString path, QString title) {
    wait(
        [&] {
          auto *tab = tabAt(index);
          return tab && tab->isVisible() && tab->property("checked").toBool() &&
                 clean(tab->property("text").toString()) == title &&
                 view->property("activeLocation").toString() == path &&
                 w->property("activeTab").toInt() == index &&
                 !model->property("busy").toBool() &&
                 !model->property("refreshing").toBool() &&
                 model->property("error").toString().isEmpty();
        },
        title);
    if (path.startsWith("/work/home/")) {
      int role = model->roleNames().key("entryUri", -1);
      wait(
          [&] {
            return role >= 0 && model->rowCount() == 1 &&
                   QUrl(model->index(0, 0).data(role).toString())
                           .toLocalFile() == path + "/marker";
          },
          "marker");
    }
  };
  auto go = [&](QString name) {
    QString path = name.isEmpty() ? "/work/home" : "/work/home/" + name;
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    wait([&] { return field->hasActiveFocus(); }, "focus");
    field->setProperty("text",
                       QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded));
    QTest::keyClick(w, Qt::Key_Return);
  };
  auto phase = qgetenv("SESSION_STEP");
  if (phase == "restore" && eval("window.closedTabGroups.length") != "0")
    std::exit(1);
  if (phase == "create") {
    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
    check(1, "/work/home", "Home");
#include "tab-close.inc"
#include "tab-groups.inc"
#include "tab-policy.inc"
    for (QString n : QStringList{"Мои фото", "Ёж", "50%", "#", "😀", "%20"}) {
      go(n);
      check(1, "/work/home/" + n, n);
    }
    eval("window.arrangeTabs('duplicate',1)");
    check(2, "/work/home/%20", "%20");
    go("A/common/Фото");
    check(2, "/work/home/A/common/Фото", "Фото");
    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
    check(3, "/work/home/A/common/Фото", "Фото");
    go("B/common/Фото");
    check(3, "/work/home/B/common/Фото", "Фото — B/common");
    auto *tab = tabAt(2);
    if (!tab || clean(tab->property("text").toString()) != "Фото — A/common")
      std::exit(1);
    tab->forceActiveFocus(Qt::TabFocusReason);
    wait([&] { return tab->hasActiveFocus(); }, "tab focus");
    auto *tip = tab->findChild<QObject *>("locationTabTip2");
    wait(
        [&] {
          return tip && tip->property("visible").toBool() &&
                 clean(tip->property("text").toString()) ==
                     QUrl::fromLocalFile("/work/home/A/common/Фото")
                         .toString(QUrl::FullyEncoded);
        },
        "tooltip");
    auto *accessible = QAccessible::queryAccessibleInterface(tab);
    if (!accessible ||
        clean(accessible->text(QAccessible::Name)) != "Фото — A/common" ||
        accessible->text(QAccessible::Description) !=
            tip->property("text").toString()) {
      fprintf(stderr, "FAIL accessible tab detail\n");
      std::exit(1);
    }
    view->forceActiveFocus();
    QTest::mouseMove(w, QPoint(3, 3));
    wait([&] { return !tip->property("visible").toBool(); }, "hide");
    QTest::mouseMove(w,
                     tab->mapToScene(tab->boundingRect().center()).toPoint());
    wait([&] { return tip->property("visible").toBool(); }, "hover");
    QTest::mouseMove(w, QPoint(3, 3));
    QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
    check(2, "/work/home/A/common/Фото", "Фото");
    QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
  } else {
    check(1, "/work/home/%20", "Pinned and locked: %20");
    go("Ёж");
    check(2, "/work/home/Ёж", "Ёж");
    QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
    check(1, "/work/home/%20", "Pinned and locked: %20");
    eval("tabMenu.row = 1; tabMenu.togglePolicy(1); tabMenu.togglePolicy(2)");
    fprintf(stderr, "PASS restored policies redirect\n");
  }
  check(1, "/work/home/%20", "%20");
  QQuickWindow peer;
  peer.show();
  peer.requestActivate();
  wait([&] { return peer.isActive(); }, "peer window");
  w->requestActivate();
  wait([&] { return w->isActive(); }, "return");
  peer.hide();
  check(1, "/work/home/%20", "%20");
  const auto lines =
      clean(eval("JSON.stringify(window.describeTabs(['file:///','file:///"
                 "raw-%FF','archive:///a%20b.zip!/','search:///.hics-saved/"
                 "q','sftp://me:secret@nas/"
                 "%D0%A4%D0%BE%D1%82%D0%BE?password=secret','/local/Фото']))"));
  auto rows = QJsonDocument::fromJson(lines.toUtf8()).array();
  QStringList expected{"/",          "raw-�[FF]",   "a b.zip", "Saved search",
                       "Фото — nas", "Фото — local"};
  if (rows.size() != expected.size() || lines.contains("secret"))
    std::exit(1);
  for (int i = 0; i < rows.size(); ++i)
    if (rows.at(i).toObject()["title"].toString() != expected.at(i)) {
      if (auto *tab = tabAt(w->property("activeTab").toInt()))
        fprintf(stderr, "tab %s checked=%d\n",
                qPrintable(tab->property("text").toString()),
                tab->property("checked").toBool());
      fprintf(stderr, "FAIL title %d\n", i);
      std::exit(1);
    }
  if (phase == "create")
    eval("tabMenu.row = 1; tabMenu.togglePolicy(1); tabMenu.togglePolicy(2)");
  fprintf(stderr, "PASS tab labels %s\n", phase.constData());
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isExposed())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (model && model->rowCount() && !model->property("busy").toBool()) {
        timer->stop();
        run(w, model);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(start)
