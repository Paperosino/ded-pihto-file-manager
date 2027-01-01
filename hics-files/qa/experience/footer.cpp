#include <fcntl.h>
#include <sys/stat.h>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <array>
#include <cstdlib>
static void check(bool ok, const char *why) {
  if (!ok) {
    fprintf(stderr, "FAIL footer %s\n", why);
    std::exit(1);
  }
}
static void probe(QQuickWindow *w, QQmlEngine *) {
  auto item = [&](const char *name) {
    auto i = w->findChild<QQuickItem *>(name);
    check(i, name);
    return i;
  };
  auto v = item("listViewport"), clear = item("clearAllSelectionButton"),
       bar = item("statusBar"), label = item("statusLabel");
  auto frame = [&] {
    for (int n = 0; n < 3; n++) {
      QSignalSpy spy(w, &QQuickWindow::frameSwapped);
      w->update();
      check(QTest::qWaitFor([&] { return spy.count() > 0; }, 2000), "frame");
    }
  };
  auto rect = [](QQuickItem *i) {
    return i->mapRectToScene(i->boundingRect());
  };
  auto click = [&](QQuickItem *i) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      rect(i).center().toPoint());
    frame();
  };
  if (qgetenv("FOOTER_SCALE") == "150") {
    QFont font = w->property("font").value<QFont>();
    font.setPointSizeF(16.5);
    check(w->setProperty("font", font), "window font");
    frame();
    check(label->property("contentHeight").toDouble() > 17, "large text");
  }
#include "pair-navigation.inc"
#include "name-review.inc"
#include "action-builder.inc"
#include "context-editor.inc"
#include "toolbar-editor.inc"
#include "toolbar-overflow.inc"
#include "footer-sizes.inc"
  bool fixed = qgetenv("FOOTER_MODE") == "fixed";
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 80; }),
        "file count");
  for (auto size : {QSize(1024, 600), QSize(1366, 768)}) {
    w->resize(size);
    frame();
    check(w->size() == size, "size");
    auto measure = [&](const char *phase) {
      int rows = 0;
      QRectF hit;
      auto content = v->property("contentItem").value<QQuickItem *>();
      check(content, "content");
      for (auto c : content->childItems()) {
        if (!c->isVisible() || !c->property("name").isValid() ||
            !rect(v).contains(rect(c)))
          continue;
        ++rows;
        if (c->property("index").toInt() == 1)
          hit = rect(c);
      }
      fprintf(stderr,
              "%d %s nav=%g actions=%g tabs=%g top=%g height=%g rows=%d y=%g "
              "status=%g textHeight=%g text=%s\n",
              size.width(), phase, item("navigationToolbar")->height(),
              item("actionToolbar")->height(), item("locationTabBar")->height(),
              rect(v).top(), v->height(), rows, hit.top(), bar->height(),
              label->property("contentHeight").toDouble(),
              qPrintable(label->property("text").toString()));
      check(!hit.isEmpty(), "second row");
      check(w->grabWindow().save(
                QString("/work/%1-%2.png").arg(size.width()).arg(phase)),
            "image");
      return std::tuple{hit, rect(v), rows};
    };
    check(!clear->isVisible(), "initial selection");
    auto before = measure("empty");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      std::get<0>(before).center().toPoint());
    frame();
    check(clear->isVisible(), "selected");
    auto after = measure("one");
    if (fixed) {
      check(before == after, "row shifted");
      check(rect(bar).contains(rect(clear)) && clear->width() >= 44 &&
                clear->height() >= 44 && label->width() > 0 &&
                !rect(label).intersects(rect(clear)),
            "clear bounds");
      auto toggle = item("statusDetailsToggle"),
           details = item("statusDetails");
      click(toggle);
      check(details->isVisible() &&
                details->property("text").toString().contains(
                    label->property("text").toString()),
            "details");
      toggle->forceActiveFocus();
      QTest::keyClick(w, Qt::Key_Space);
      frame();
      check(!details->isVisible(), "collapse");
    }
    click(clear);
    check(!clear->isVisible(), "cleared");
    check(measure("clear") == before, "restore");
  }
  fprintf(stderr, "PASS footer\n");
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus() && qmlEngine(view)) {
        timer->stop();
        probe(w, qmlEngine(view));
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
