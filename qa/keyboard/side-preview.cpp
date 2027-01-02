// §13 rows 70 and 103. Geometry is a fixture; all actions are key events.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QImage>
#include <QKeyEvent>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static QString label(QString value) {
  if (value.startsWith(QChar(0x2068)) && value.endsWith(QChar(0x2069)))
    return value.mid(1, value.size() - 2);
  return value;
}

static QRect visibleRect(QQuickItem *item, const QRect &bounds) {
  if (!item || !item->isVisible())
    return {};
  auto rect = item->mapRectToScene(item->boundingRect())
                  .toAlignedRect()
                  .intersected(bounds);
  for (auto *p = item; p; p = p->parentItem()) {
    if (p->opacity() <= 0)
      return {};
    if (p->clip())
      rect &= p->mapRectToScene(p->clipRect()).toAlignedRect();
  }
  return rect;
}

// Require glyph contrast in the actual frame, independently of QML properties.
static bool ink(const QImage &frame, QRect rect) {
  if (rect.width() < 4 || rect.height() < 6)
    return false;
  int low = 255, high = 0;
  for (int y = rect.top(); y <= rect.bottom(); ++y)
    for (int x = rect.left(); x <= rect.right(); ++x) {
      const int gray = qGray(frame.pixel(x, y));
      low = qMin(low, gray);
      high = qMax(high, gray);
      if (high - low >= 40)
        return true;
    }
  return false;
}

static void physical(QQuickWindow *window, Qt::Key key, quint32 scan,
                     const QString &text) {
  for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
    QKeyEvent event(type, key, Qt::NoModifier, scan, 0, 0, text);
    QCoreApplication::sendEvent(window, &event);
  }
}

static void exercise(QQuickWindow *w, QAbstractItemModel *model,
                     QQuickItem *view) {
  const auto phase = qgetenv("PHASE");
  const QSize size(qEnvironmentVariableIntValue("WIDTH"),
                   qEnvironmentVariableIntValue("HEIGHT"));
  const int role = model->roleNames().key("name", -1);
  const QStringList names{"a.txt", "b.txt"}, texts{"MMMMMMMM", "iii"};
  auto item = [w](const char *name) {
    return w->findChild<QQuickItem *>(name);
  };
  auto panel = [&] { return item("sidePreviewPanel"); };
  auto text = [&](const char *name) {
    auto *p = item(name);
    return p ? p->property("text").toString() : QString();
  };
  auto cursor = [&] { return view->property("currentIndex").toInt(); };
  auto vim = [&] { return w->property("vimMode").toBool(); };
  auto fail = [&](const char *why) {
    fprintf(stderr, "FAIL %s stage=%s\n", why, phase.constData());
    qCritical() << "FAIL" << why << w->size() << "focus" << w->activeFocusItem()
                << "cursor" << cursor() << "vim" << vim() << "panel" << panel()
                << text("sidePreviewName") << text("sidePreviewText");
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto expect = [&](auto condition, const char *why) {
    if (!QTest::qWaitFor(condition, 6000))
      fail(why);
  };
  auto ready = [&] {
    return w->size() == size && w->isActive() && view->hasActiveFocus() &&
           model->property("location").toString() == "/work/home" &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !view->property("switching").toBool() && model->rowCount() == 2 &&
           role >= 0 &&
           label(model->index(0, 0).data(role).toString()) == names.at(0) &&
           label(model->index(1, 0).data(role).toString()) == names.at(1);
  };
  auto hidden = [&] {
    for (const char *name :
         {"sidePreviewPanel", "sidePreviewName", "sidePreviewText"}) {
      auto *p = item(name);
      if (p && p->isVisible())
        return false;
    }
    return true;
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, k, mods);
  };
  w->resize(size);
  expect(
      [&] {
        return ready() && hidden() && w->property("vimMode").isValid() &&
               !vim();
      },
      "fresh folder");
  if (view->property("mode").toString() != "list")
    key(Qt::Key_2, Qt::ControlModifier);
  expect([&] { return ready() && view->property("mode").toString() == "list"; },
         "details list");
  QObject scope;
  bool watch = true, lost = false;
  QObject::connect(view, &QQuickItem::activeFocusChanged, &scope,
                   [&](bool active) {
                     if (watch && !active)
                       lost = true;
                   });
  auto at = [&](int row) {
    return ready() && !lost && cursor() == row &&
           view->property("mode").toString() == "list";
  };
  auto save = [&](const QImage &image, const QString &name) {
    if (!image.save("/work/" + name + ".png"))
      fail("save frame");
  };
  QRect bodyRect;
  QImage bodyPixels;
  auto shown = [&](int row, const QString &name,
                   const QImage &expected = QImage()) {
    QImage crop, frame;
    QElapsedTimer stable;
    expect(
        [&] {
          if (!at(row) || label(text("sidePreviewName")) != names.at(row) ||
              text("sidePreviewText") != texts.at(row))
            return false;
          frame = w->grabWindow().convertToFormat(QImage::Format_RGB32);
          if (frame.size() != size)
            return false;
          auto *container = panel();
          const auto area = visibleRect(container, frame.rect());
          if (area.isEmpty())
            return false;
          for (const char *id : {"sidePreviewName", "sidePreviewText"}) {
            auto *child = item(id);
            if (!child || !container->isAncestorOf(child) ||
                !ink(frame, visibleRect(child, area)))
              return false;
          }
          const auto candidate = frame.copy(area);
          if (!expected.isNull() && candidate != expected)
            return false;
          // Do not store an intermediate opening animation as the reference.
          if (candidate != crop) {
            crop = candidate;
            stable.start();
            return false;
          }
          if (stable.elapsed() < 100)
            return false;
          bodyRect = visibleRect(item("sidePreviewText"), area);
          bodyPixels = frame.copy(bodyRect);
          return true;
        },
        qPrintable(name));
    save(frame, name);
    save(crop, name + "-panel");
    return crop;
  };
  auto close = [&](int row, const QString &name) {
    QImage frame;
    expect(
        [&] {
          if (!hidden() || !at(row))
            return false;
          frame = w->grabWindow().convertToFormat(QImage::Format_RGB32);
          return frame.size() == size && frame.copy(bodyRect) != bodyPixels;
        },
        "panel did not close, stale text pixels or focus lost");
    save(frame, name);
  };
  auto toggle = [&] { key(Qt::Key_O, Qt::ControlModifier | Qt::AltModifier); };
  key(Qt::Key_Home);
  expect([&] { return at(0) && hidden(); }, "Home");
  if (phase == "region" || phase == "tree" || phase == "address" ||
      phase == "rename") {
    toggle();
    shown(0, "open");
    watch = false; // These cases intentionally leave or switch the view.
    const auto list = [&] {
      return view->property("mode").toString() == "list";
    };
    const auto open = [&] {
      return panel() && panel()->isVisible() && panel()->width() > 0 &&
             panel()->height() > 0;
    };
    const auto previewA = [&] {
      return open() && label(text("sidePreviewName")) == names.at(0) &&
             text("sidePreviewText") == texts.at(0);
    };
    auto ctrl4 = [&] { key(Qt::Key_4, Qt::ControlModifier); };
    if (phase == "region") {
      key(Qt::Key_L, Qt::ControlModifier);
      expect(
          [&] {
            return item("addressField") &&
                   item("addressField")->hasActiveFocus();
          },
          "address before header navigation");
      auto outside = [&] {
        auto *focus = w->activeFocusItem();
        return focus && focus->isVisible() && focus->isEnabled() &&
               !view->hasActiveFocus() &&
               !focus->property("inputMethodComposing").isValid() && list() &&
               previewA() && !panel()->hasActiveFocus();
      };
      for (int i = 0; i < 32 && !outside(); ++i)
        key(Qt::Key_Tab);
      expect(outside, "non-editor outside the view and preview");
      save(w->grabWindow(), "outside");
      ctrl4();
      expect(
          [&] {
            return previewA() && panel()->hasActiveFocus() &&
                   !view->hasActiveFocus() && list() && cursor() == 0;
          },
          "Ctrl+4 did not focus the preview from an outside control");
      save(w->grabWindow(), "focused");
      auto *body = item("sidePreviewText");
      expect([&] { return body && body->hasActiveFocus() && body->property("readOnly").toBool(); },
             "keyboard access to read-only text");
      key(Qt::Key_A, Qt::ControlModifier);
      expect([&] { return body->property("selectedText").toString() == texts.at(0); },
             "select preview text");
      QGuiApplication::clipboard()->clear();
      key(Qt::Key_C, Qt::ControlModifier);
      expect([&] { return QGuiApplication::clipboard()->text() == texts.at(0) && cursor() == 0; },
             "copy text instead of file");
      key(Qt::Key_Escape);
      expect([&] { return at(0) && previewA() && !panel()->hasActiveFocus(); },
             "Escape did not return to the same row with preview open");
      save(w->grabWindow(), "returned");
      key(Qt::Key_Down);
      shown(1, "moved");
    } else if (phase == "tree") {
      ctrl4();
      expect(
          [&] {
            auto *tree = item("treeViewport");
            return ready() && view->property("mode").toString() == "tree" &&
                   view->property("treeActive").toBool() && tree &&
                   tree->isVisible() && tree->property("count").toInt() == 2 &&
                   open() && !panel()->hasActiveFocus();
          },
          "Ctrl+4 inside list did not show a populated tree");
      save(w->grabWindow(), "tree");
      key(Qt::Key_2, Qt::ControlModifier);
      expect([&] { return ready() && list() && open(); },
             "Ctrl+2 did not restore list");
      key(Qt::Key_Home);
      shown(0, "restored");
    } else {
      const bool rename = phase == "rename";
      const auto name = rename ? "newFolderName" : "addressField";
      if (rename)
        key(Qt::Key_F2);
      else
        key(Qt::Key_L, Qt::ControlModifier);
      expect(
          [&] {
            return item(name) && item(name)->hasActiveFocus() &&
                   (!rename || view->property("renamingEntry").toBool());
          },
          "editor did not receive focus");
      QPointer<QQuickItem> field = item(name);
      bool diverted = false;
      QObject guard;
      QObject::connect(field.data(), &QQuickItem::activeFocusChanged, &guard,
                       [&](bool active) {
                         if (!active)
                           diverted = true;
                       });
      auto editing = [&](const QString &draft) {
        return !diverted && field && field->hasActiveFocus() &&
               field->property("text").toString() == draft && list() &&
               open() && !panel()->hasActiveFocus() &&
               (!rename || view->property("renamingEntry").toBool());
      };
      key(Qt::Key_A, Qt::ControlModifier);
      QTest::keyClick(w, 'x');
      expect([&] { return editing("x"); }, "editable draft");
      ctrl4();
      if (!editing("x"))
        fail("Ctrl+4 intercepted editing");
      QTest::keyClick(w, 'y');
      expect([&] { return editing("xy"); },
             "editor lost the next input after Ctrl+4");
      save(w->grabWindow(), "editing");
      QObject::disconnect(field.data(), nullptr, &guard, nullptr);
      key(Qt::Key_Escape);
      expect(
          [&] {
            return at(0) && previewA() &&
                   !view->property("newFolderEditing").toBool() &&
                   !view->property("renamingEntry").toBool();
          },
          "cancel draft");
      save(w->grabWindow(), "cancelled");
    }
  } else if (phase == "reference") {
    key(Qt::Key_Down);
    expect([&] { return at(1) && hidden(); }, "clean second row");
    toggle();
    shown(1, "clean-b");
    toggle();
    close(1, "closed-b");
  } else {
    const auto clean = QImage("/reference/clean-b-panel.png")
                           .convertToFormat(QImage::Format_RGB32);
    if (clean.isNull())
      fail("missing fresh B reference");
    toggle();
    const auto first = shown(0, "first-a");
    const auto firstBody = bodyPixels;
    if (first == clean)
      fail("identical panel pixels for different content");
    key(Qt::Key_Down);
    shown(1, "down-b", clean);
    if (bodyPixels == firstBody)
      fail("only the title changed");
    key(Qt::Key_Home);
    shown(0, "home-a", first);
    toggle();
    close(0, "closed-a");
    watch = false;
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    expect(
        [&] {
          auto *query = item("commandQuery");
          return query && query->hasActiveFocus();
        },
        "command palette focus");
    for (char c : QByteArray("vim"))
      QTest::keyClick(w, c);
    auto *palette = w->findChild<QObject *>("commandPalette");
    expect(
        [&] {
          return palette &&
                 palette->property("selectedCode").toString() == "vim";
        },
        "Vim command");
    key(Qt::Key_Return);
    expect([&] { return vim() && hidden() && at(0); }, "enter Vim");
    watch = true;
    auto zi = [&](bool opening) {
      physical(w, Qt::Key_Z, 52, "z");
      if (!vim() || !at(0) || hidden() != opening)
        fail("z alone changed preview");
      physical(w, Qt::Key_I, 31, "i");
    };
    zi(true);
    shown(0, "vim-a");
    zi(false);
    close(0, "vim-closed");
    if (!vim())
      fail("zi left Vim mode");
  }
  fprintf(stderr, "side-preview verified %dx%d %s\n", size.width(),
          size.height(), phase.constData());
  qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (!model || !view || model->rowCount() != 2 || !view->hasActiveFocus())
        continue;
      timer->stop();
      exercise(w, model, view);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
