#include "../choose-folder.hpp"
#include "../primary-filter.hpp"
#include <QJsonArray>
#include <unistd.h>
#include <QClipboard>
#include <QAccessible>
#include <QProcess>
#include <QMimeData>
#include <QJSValue>
#include <QDragEnterEvent>
#include <QIcon>
#include <QPalette>
#include <sys/statvfs.h>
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
#include <QQmlContext>
#include <QQmlExpression>
#include <QQmlProperty>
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
#include "ux-split.inc"
#include "ux-position.inc"
#include "ux-density.inc"
#include "ux-header.inc"
#include "ux-copy.inc"
#include "ux-path.inc"
#include "ux-gallery.inc"
#include "ux-icons.inc"
#include "ux-removal.inc"
#include "ux-grid.inc"
#include "pair-navigation.inc"
#include "name-review.inc"
#include "action-builder.inc"
#include "ux-contexts.inc"
#include "context-editor.inc"
#include "toolbar-editor.inc"
#include "toolbar-overflow.inc"
#include "footer-sizes.inc"
#include "qt-appearance.inc"
#include "clipboard-document.inc"
#include "image-action.inc"
#include "photo-review.inc"
#include "video-timeline.inc"
#include "project-files.inc"
#include "archive-work.inc"
#include "batch-extract.inc"
#include "aes-tree.inc"
#include "settings-transfer.inc"
#include "window-profiles.inc"
#include "settings-center.inc"
#include "sort-keys.inc"
#include "compact-grid.inc"
#include "icon-caption.inc"
#include "folder-art.inc"
#include "row-rules.inc"
#include "folder-purpose.inc"
#include "list-thumbnails.inc"
#include "column-widths.inc"
  bool fixed = qgetenv("FOOTER_MODE") == "fixed";
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 80; }),
        "file count");
  if (qgetenv("FOOTER_MODE") == "classic" || qgetenv("FOOTER_MODE") == "boxes") {
    const bool boxes = qgetenv("FOOTER_MODE") == "boxes";
    w->resize(1366, 768);
    frame();
    auto row = [&](int index) -> QQuickItem * {
      for (auto c : v->property("contentItem").value<QQuickItem *>()->childItems())
        if (c->property("name").isValid() && c->property("index").toInt() == index)
          return c;
      return nullptr;
    };
    auto choose = [&](int index, Qt::KeyboardModifiers modifiers, int mask) {
      check(row(index), "target row");
      const auto pos = rect(row(index)).center().toPoint();
      QTest::mouseMove(w, pos);
      frame();
      QTest::mouseClick(w, Qt::LeftButton, modifiers, pos);
      frame();
      int actual = 0;
      for (int i = 0; i < 6; ++i)
        if (row(i) && row(i)->property("isSelected").toBool()) actual |= (1 << i);
      fprintf(stderr, "index=%d expected=%d actual=%d\n", index, mask, actual);
      for (int i = 0; i < 6; ++i) {
        auto *r = row(i);
        check(r && r->property("isSelected").toBool() == bool(mask & (1 << i)),
              "selection membership");
      }
      auto *box = row(index)->findChild<QQuickItem *>("rowSelectionBox");
      check(bool(box && box->isVisible()) == boxes, "checkbox policy");
      auto *mark = row(index)->findChild<QQuickItem *>("selectionMark");
      check(mark && !mark->isVisible(), "redundant vertical mark");
    };
    auto checkFocus = [&](int index, bool keyboard) {
      auto *current = row(index);
      check(current && current->property("focusedRow").toBool() &&
                current->property("isSelected").toBool(),
            "cursor and selection");
      auto *highlight = current->findChild<QQuickItem *>("rowFocusSurface");
      check(highlight && highlight->isVisible() &&
                highlight->property("color").value<QColor>().alpha() > 0,
            "selection fill");
      const auto stroke = QQmlProperty::read(highlight, "border.width");
      check(stroke.isValid() && (keyboard ? stroke.toReal() >= 2 : stroke.toReal() == 0),
            "focus modality");
    };
    choose(0, Qt::NoModifier, 1);
    checkFocus(0, false);
    check(w->grabWindow().save("/work/mouse.png"), "mouse image");
    QTest::keyClick(w, Qt::Key_Down);
    frame();
    checkFocus(1, true);
    check(w->grabWindow().save("/work/keyboard.png"), "keyboard image");
    choose(4, Qt::NoModifier, 16);
    checkFocus(4, false);
    choose(1, Qt::NoModifier, 2);
    choose(5, Qt::ControlModifier, 34);
    // Ctrl toggles membership while keeping the plain click anchor at 1.
    choose(3, Qt::ControlModifier | Qt::ShiftModifier, 46);
    choose(1, Qt::NoModifier, 2);
    choose(3, Qt::ShiftModifier, 14);
    choose(2, Qt::ControlModifier, 10);
    check(w->grabWindow().save("/work/selected.png"), "selection image");
    fprintf(stderr, "PASS footer selection boxes=%d\n", boxes);
    qApp->quit();
    return;
  }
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
  if (qgetenv("FOOTER_MODE") == "ux-density-device") QTest::createTouchDevice();
  if (qgetenv("FOOTER_MODE").startsWith("qt-"))
    QIcon::setThemeName(qgetenv("FOOTER_MODE").startsWith("qt-weston") ? "breeze" : "Adwaita");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (qgetenv("FOOTER_MODE").startsWith("window-profiles") &&
          qgetenv("FOOTER_MODE").endsWith("-restart")) {
        auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
        if (other && other->hasActiveFocus()) view = other;
        static int attempts = 0;
        if (++attempts == 60) {
          qWarning() << "Profile startup focus" << w->activeFocusItem();
          w->grabWindow().save("/work/startup.png");
        }
      }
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
