#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <sys/stat.h>

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *m = w->findChild<QAbstractItemModel *>("folderModel");
  auto *status = item("statusLabel");
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    qWarning() << reason << m->rowCount() << m->property("hiddenCount")
               << m->property("location") << w->activeFocusItem();
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto wait = [&](int count, int hidden) {
    check(QTest::qWaitFor([&] {
            return m->rowCount() == count && !m->property("busy").toBool() &&
                   !m->property("refreshing").toBool() &&
                   m->property("hiddenCount").toInt() == hidden;
          }),
          "projection");
  };
  auto frame = [&](QString name) {
    QSignalSpy spy(w, &QQuickWindow::frameSwapped);
    w->update();
    check(QTest::qWaitFor([&] { return !spy.isEmpty(); }), "frame");
    check(w->grabWindow().save("/work/" + name + ".png"), "capture");
  };
  auto activate = [&](const char *action) {
    auto *view = item("viewButton");
    check(view && view->isVisible(), "view button");
    view->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
    auto opened = [&](const char *id) {
      auto *menu = w->findChild<QObject *>(id);
      check(menu && QTest::qWaitFor([&] {
              return menu->property("opened").toBool() &&
                     menu->property("scale").toReal() >= 0.999;
            }),
            id);
      return menu;
    };
    auto *menu = opened("viewMenu");
    auto focus = [&](const QString &title) {
      auto match = [&] {
        auto *i = w->activeFocusItem();
        return i && i->property("text").toString() == title;
      };
      QTest::keyClick(w, Qt::Key_Home);
      for (int n = 0; n <= menu->property("count").toInt() && !match(); ++n)
        QTest::keyClick(w, Qt::Key_Down);
      check(match(), qPrintable(title));
    };
    for (auto *id : {"viewOptionsMenu", "hideInViewMenu"}) {
      auto *child = w->findChild<QObject *>(id);
      check(child && child->property("enabled").toBool(), id);
      focus(child->property("title").toString());
      QTest::keyClick(w, Qt::Key_Right);
      menu = opened(id);
    }
    auto *cmd = item(action);
    check(cmd && cmd->isEnabled(), action);
    focus(cmd->property("text").toString());
    if (QString(action) == "hideForVisit")
      frame("options");
    QTest::keyClick(w, Qt::Key_Return);
    check(QTest::qWaitFor([&] {
            return !w->findChild<QObject *>("viewMenu")
                        ->property("chainOpen")
                        .toBool();
          }),
          "closed");
  };
  auto toggle = [&] { QTest::keyClick(w, Qt::Key_H, Qt::ControlModifier); };
  wait(2, 2);
  check(status && status->property("text").toString().contains("2"), "counter");
  QTest::keyClick(w, Qt::Key_Home);
  activate("hideForVisit");
  wait(1, 3);
  check(status->property("text").toString().contains("3"), "excluded count");
  frame("hidden");
  toggle();
  wait(4, 3);
  frame("all");
  toggle();
  wait(1, 3);
  activate("clearHiddenRules");
  wait(2, 2);
  QTest::keyClick(w, Qt::Key_Home);
  activate("hideForPane");
  wait(1, 3);
  QTest::keyClick(w, Qt::Key_Up, Qt::AltModifier);
  check(QTest::qWaitFor([&] {
          return m->property("location").toString() == "/work" &&
                 !m->property("busy").toBool();
        }),
        "up");
  QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
  wait(1, 3);
  activate("clearHiddenRules");
  wait(2, 2);
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
  auto *query = item("searchQuery");
  check(query && QTest::qWaitFor([&] { return query->hasActiveFocus(); }),
        "search");
  query->setProperty("text", "secret.txt");
  QTest::keyClick(w, Qt::Key_Return);
  auto *list = item("searchResults");
  auto *coverage = item("showSearchCoverage");
  check(list && coverage && QTest::qWaitFor([&] {
          return list->property("count") == 1 && coverage->isVisible();
        }),
        "hidden result");
  coverage->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Space);
  auto *note = item("coverageExplanation");
  check(note && QTest::qWaitFor([&] {
          return note->isVisible() &&
                 note->property("text").toString().contains(".hidden");
        }),
        "explanation");
  frame("coverage");
  fprintf(stderr, "PASS hidden rules\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() || folder->rowCount() != 2)
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
