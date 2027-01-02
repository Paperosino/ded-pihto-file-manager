#include "../primary-filter.hpp"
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
#include <QUrl>

static void probe(QQuickWindow *w, QQuickItem *view) {
  const auto filterControl = primaryFilterControls(w);
  auto item = [&](const char *name) {
    auto *i = w->findChild<QQuickItem *>(name);
    if (!i) {
      qCritical() << "Missing" << name;
      std::exit(1);
    }
    return i;
  };
  auto *button = item("filterButton");
  auto *needle = filterControl("filterNeedle");
  auto *reset = filterControl("resetFilter");
  auto *primary = view;
  auto count = [&] {
    return view->property("activeDirectoryModel")
        .value<QObject *>()
        ->property("count")
        .toInt();
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      fprintf(stderr, "filter failure %s count=%d selected=%d off=%d width=%d\n", label,count(),primary->property("selectionCount").toInt(), primary->property("offProjectionSelectionCount").toInt(),w->width());
      w->grabWindow().save("/work/fail.png");
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << needle->property("text") << count()
                  << primary->property("selectionCount");
      std::exit(1);
    }
  };
  auto click = [&](QQuickItem *i) {
    wait([&] { return i->isVisible() && i->isEnabled(); },
         i->objectName().toUtf8().constData());
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  wait([&] { return count() == 2; }, "fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  wait([&] { return primary->property("selectionCount").toInt() == 2; },
       "select");
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
  wait([&] { return needle->hasActiveFocus() && filterControl("filterScope")->isVisible(); }, "folder scope");
  QTest::keyClick(w, Qt::Key_Z);
  wait([&] { return count() == 1 && primary->property("selectionCount").toInt() == 1 &&
                    primary->property("offProjectionSelectionCount").toInt() == 1 &&
                    item("retainedSelectionNotice")->isVisible(); }, "hidden selection warning");
  QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return !needle->isVisible() && count() == 2 &&
                    primary->property("selectionCount").toInt() == 2; }, "selection restored");
  // Expose the split and filter buttons before exercising pointer activation.
  w->resize(2560, w->height());
  click(item("splitPanelButton"));
  wait(
      [&] {
        auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
        if (!other || !other->hasActiveFocus())
          return false;
        view = other;
        return count() == 2;
      },
      "split");
  click(button);
  wait([&] { return needle->hasActiveFocus(); }, "filter");
  QTest::keyClick(w, Qt::Key_Z);
  wait([&] { return count() == 1; }, "filtered");
  click(view);
  wait(
      [&] {
        return view->hasActiveFocus() && button->property("checked").toBool();
      },
      "list");
  click(button);
  wait(
      [&] {
        return needle->hasActiveFocus() && needle->property("text") == "z";
      },
      "refocus");
  QTest::keyClick(w, Qt::Key_X);
  wait(
      [&] {
        return count() == 0 && filterControl("filterResultCount")->isVisible() &&
               filterControl("filterResultCount")->property("text").toString() ==
                   "0 of 2";
      },
      "empty");
  if (!w->grabWindow().save("/work/zero.png"))
    std::exit(1);
  click(reset);
  wait(
      [&] {
        return count() == 2 && !reset->isVisible() &&
               needle->hasActiveFocus() &&
               primary->property("selectionCount").toInt() == 2;
      },
      "reset");
  QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return !needle->isVisible() && view->hasActiveFocus(); },
       "escape");
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
  wait([&] { return needle->hasActiveFocus(); }, "shortcut");
  QTest::keyClick(w, Qt::Key_Z);
  click(filterControl("filterFindBelow"));
  wait([&] {
    auto *field = w->findChild<QQuickItem *>("searchQuery");
    return field && field->hasActiveFocus();
  }, "subfolder search");
  QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return needle->isVisible() && needle->property("text") == "z" &&
                    !item("searchQuery")->isVisible(); }, "preserved filter");
  fprintf(stderr,
          "PASS filter actions split refocus count reset escape shortcut\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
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
