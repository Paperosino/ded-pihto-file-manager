// F03/F04, packaged Qt application in an isolated fixture.
#include <QClipboard>
#include <QDir>
#include <QFontMetricsF>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QSignalSpy>
static void probe(QQuickWindow *w, QQmlEngine *) {
  auto *bar = w->findChild<QQuickItem *>("addressCrumbs");
  auto *field = w->findChild<QQuickItem *>("addressField");
  auto *view = w->findChild<QQuickItem *>("folderView");
  if (!bar || !field || !view)
    std::exit(1);
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      w->grabWindow().save("/work/fail.png");
      qWarning() << "location" << view->property("activeLocation");
      fprintf(stderr, "FAIL %s rtl=%d width=%g x=%g\n", label,
              w->property("mirrored").toBool(), bar->width(),
              bar->property("contentX").toDouble());
      for (auto name :
           {"availableWidth", "layoutDirection", "effectiveLayoutDirection",
            "contentWidth", "count", "x"})
        fprintf(stderr, "%s=%s ", name,
                qPrintable(bar->property(name).toString()));
      qWarning() << "FAIL" << label << field->property("text") << bar->width()
                 << bar->property("contentWidth") << bar->property("contentX")
                 << w->activeFocusItem();
      std::exit(1);
    }
  };
  auto item = [&](int depth) {
    QQmlExpression expr(qmlContext(bar), bar,
                        QString("itemAtIndex(%1)").arg(depth));
    auto *row = qvariant_cast<QQuickItem *>(expr.evaluate());
    return row ? row->findChild<QQuickItem *>(QString("crumb-%1").arg(depth))
               : nullptr;
  };
  auto shown = [&](int depth) {
    auto *b = item(depth);
    if (!b || !b->isVisible())
      return false;
    auto x = b->mapToItem(bar, QPointF()).x();
    return x >= -1 && x + b->width() <= bar->width() + 1;
  };
  auto click = [&](QQuickItem *b, double x) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      b->mapToScene(QPointF(x, b->height() / 2)).toPoint());
  };
  auto selected = [&] {
    return field->hasActiveFocus() &&
           !field->property("text").toString().isEmpty() &&
           field->property("selectedText") == field->property("text");
  };
  auto edit = [&] {
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    wait(selected, "Ctrl+L");
  };
  auto go = [&](QString input, QString path) {
    edit();
    if (input.contains(' ')) {
      field->setProperty("text", input);
      QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
      QTest::keyClick(w, Qt::Key_Backspace);
      if (!field->property("text").toString().isEmpty())
        std::exit(1);
      QTest::keyClick(w, Qt::Key_V, Qt::ControlModifier);
      wait([&] { return field->property("text").toString() == input; },
           "paste");
    } else
      field->setProperty("text", input);
    QTest::keyClick(w, Qt::Key_Return);
    wait(
        [&] {
          return view->property("activeLocation").toString() == path &&
                 shown(0) && view->hasActiveFocus();
        },
        "navigate");
  };
  auto escape = [&] {
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return view->hasActiveFocus() && shown(0); }, "escape");
  };
  const bool rtl = w->property("mirrored").toBool();
  wait([&] { return shown(2) && shown(0); }, "initial");
  const auto original = field->property("text");
  for (int hit = 0; hit < 4; ++hit) {
    auto *current = item(0);
    if (hit == 0)
      click(current, current->width() / 2);
    if (hit == 1)
      click(bar, -3);
    if (hit == 2)
      click(bar, bar->width() + 3);
    if (hit == 3) {
      auto *parent = item(1);
      click(parent, rtl ? -6 : parent->width() + 6);
    }
    wait(selected, "first click");
    escape();
  }
  edit();
  field->setProperty("text", "unknown-scheme://invalid");
  QTest::keyClick(w, Qt::Key_Return);
  wait(
      [&] {
        return field->hasActiveFocus() &&
               field->property("text") == "unknown-scheme://invalid";
      },
      "draft");
  wait(
      [&] {
        auto *banner = w->findChild<QQuickItem *>("folderErrorBanner");
        return banner && banner->isVisible() &&
               !banner->property("text").toString().isEmpty();
      },
      "explanation");
  escape();
  wait([&] { return field->property("text") == original; }, "restore");
  go("~/дом Фото/Лето", "/work/home/дом Фото/Лето");
  wait([&] { return shown(4); }, "short");
  auto *root = item(4);
  wait(
      [&] {
        return rtl ? bar->x() + bar->width() >=
                         bar->property("availableWidth").toDouble()
                   : root->mapToItem(bar->parentItem(), QPointF()).x() < 12;
      },
      "alignment");
  for (int i = 4; i > 0; --i) {
    const auto expected =
        QStringList{"/", "/work", "/work/home", "/work/home/дом Фото"}[i - 1];
    click(item(1), item(1)->width() / 2);
    wait(
        [&] {
          return view->property("activeLocation").toString() == expected &&
                 bar->property("count").toInt() == i && shown(0);
        },
        "ancestor");
  }
  go("file:///work/home", "/work/home");
  QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
  wait(
      [&] {
        return view->property("activeLocation").toString() == "/" && shown(0);
      },
      "back");
  QTest::keyClick(w, Qt::Key_Right, Qt::AltModifier);
  wait(
      [&] {
        return view->property("activeLocation").toString() == "/work/home" &&
               shown(0);
      },
      "forward");
  QString deep = "/work/home";
  for (int i = 1; i <= 20; i++)
    deep += QString("/level%1").arg(i, 2, 10, QChar('0'));
  // Construct a readable last segment above the previous 60% cap for
  // each actual viewport. Use the delegate font, including locale fallback.
  for (int width : {680, 1366, 1916, 2560}) {
    w->resize(width, 720);
    wait([&] { return w->width() == width && shown(0); }, "viewport");
    for (int n = 0; n < 3; ++n) {
      QSignalSpy swap(w, &QQuickWindow::frameSwapped);
      w->update();
      wait([&] { return !swap.isEmpty(); }, "resize frame");
    }
    const auto available = bar->property("availableWidth").toReal();
    auto *label = item(0)->property("contentItem").value<QQuickItem *>();
    if (!label || available <= 0)
      qFatal("Missing breadcrumb content");
    const QFontMetricsF metrics(label->property("font").value<QFont>());
    QString leaf = "Portfolio-";
    while (metrics.horizontalAdvance(leaf) < available * 0.72 && leaf.size() < 220)
      leaf += "M";
    leaf += QString::number(width % 10);
    fprintf(stderr, "fixture width=%d available=%.1f leaf=%.1f\n", width, available, metrics.horizontalAdvance(leaf));
    const auto location = deep + "/" + leaf;
    if (!QDir().mkdir(location))
      qFatal("Cannot create breadcrumb fixture");
    go(location, location);
    wait([&] {
      auto *current = item(0);
      if (!current || !shown(0) || !current->property("text").toString().contains(leaf))
        return false;
      auto *content = current->property("contentItem").value<QQuickItem *>();
      return content && content->property("truncated").isValid() &&
             !content->property("truncated").toBool() &&
             current->width() > bar->width() * 0.6 && !shown(22);
    }, "last directory fully readable");
    fprintf(stderr, "leaf window=%d current=%.1f available=%.1f\n", width,
            item(0)->width(), bar->property("availableWidth").toReal());
    if (!w->grabWindow().save(QString("/work/leaf-%1.png").arg(width)))
      qFatal("Cannot save breadcrumb frame");
  }
  const auto longPath = deep + "/" + QString(240, 'W');
  if (!QDir().mkdir(longPath))
    qFatal("Cannot create long breadcrumb fixture");
  go(longPath, longPath);
  w->resize(680, 720);
  wait([&] {
    return shown(0) && qAbs(item(0)->width() - bar->property("availableWidth").toReal()) < 1;
  }, "oversize leaf uses entire viewport");
  click(item(0), item(0)->width() / 2);
  wait(selected, "edit oversize leaf");
  if (!field->property("text").toString().endsWith(QString(240, 'W')))
    qFatal("Lost full directory name");
  escape();
  go(deep, deep);
  for (int width : {680, 1240}) {
    w->resize(width, 720);
    wait(
        [&] {
          return shown(0) &&
                 bar->property("contentWidth").toDouble() > bar->width();
        },
        "resize");
  }
  click(item(0), item(0)->width() / 2);
  wait(selected, "full bar");
  escape();
  auto point = bar->mapToScene(QPointF(10, 10));
  for (int i = 0; i < 80 && !shown(22); ++i) {
    QWheelEvent ev(point, w->mapToGlobal(point.toPoint()), {}, QPoint(0, 120),
                   Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
    QCoreApplication::sendEvent(w, &ev);
    QCoreApplication::processEvents();
  }
  wait([&] { return shown(22); }, "wheel");
  click(item(22), item(22)->width() / 2);
  wait([&] { return view->property("activeLocation").toString() == "/"; },
       "deep root");
  go("~", "/work/home");
  auto *first = view;
  QTest::keyClick(w, Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  wait(
      [&] {
        view = w->findChild<QQuickItem *>("folderViewSecondary");
        return view && view->hasActiveFocus() && shown(0);
      },
      "split");
  go("/work", "/work");
  wait(
      [&] {
        return first->property("activeLocation").toString() == "/work/home";
      },
      "inactive");
  edit();
  escape();
  fprintf(stderr, "PASS path bar rtl=%d\n", rtl);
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
