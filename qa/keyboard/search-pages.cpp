// REQ-KBD-001. Compare window key events with actual pointer clicks.
#include "../primary-filter.hpp"
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>

static QQuickItem *choice(QQuickItem *root, int index, const QString &label) {
  if (!root || !root->isVisible() || !root->isEnabled())
    return nullptr;
  if (root->property("index").isValid() &&
      root->property("index").toInt() == index &&
      root->property("pressed").isValid() &&
      root->property("text").toString() == label && root->width() > 0 &&
      root->height() > 0)
    return root;
  for (auto *child : root->childItems())
    if (auto *match = choice(child, index, label))
      return match;
  return nullptr;
}

static void run(QQuickWindow *w, QAbstractItemModel *folder) {
  const auto filterControl = primaryFilterControls(w);
  auto item = [w](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *view = item("folderView"), *query = item("searchQuery"),
       *hits = item("searchResults");
  auto *reset = filterControl("resetFilter");
  auto *needle = filterControl("filterNeedle"), *toggle = filterControl("filterCase"),
       *mode = filterControl("filterMode");
  auto *next = item("searchNextPage"), *prev = item("searchPrevPage");
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *search = w->findChild<QObject *>("indexedSearch");
  int role = folder->roleNames().key("entryUri", -1);
  if (!view || !query || !hits || !needle || !toggle || !mode || !next ||
      !prev || !dialog || !search || role < 0)
    std::exit(2);
  auto wait = [&](auto condition, const char *why) {
    if (QTest::qWaitFor(condition, 8000))
      return;
    auto *focus = w->activeFocusItem();
    fprintf(stderr, "FAIL search-pages %s focus=%s hits=%d prev=%d next=%d\n",
            why, focus ? qPrintable(focus->objectName()) : "-",
            hits->property("count").toInt(), int(prev->isEnabled()),
            int(next->isEnabled()));
    fprintf(stderr, "mode current=%d highlighted=%d rows=%d query=%s\n",
            mode->property("currentIndex").toInt(),
            mode->property("highlightedIndex").toInt(), folder->rowCount(),
            qPrintable(needle->property("text").toString()));
    w->grabWindow().save("/work/timeout.png");
    std::exit(1);
  };
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, k, mods);
  };
  auto click = [&](QQuickItem *control) {
    auto center = [&] {
      return control->mapToScene(control->boundingRect().center()).toPoint();
    };
    wait(
        [&] {
          return control->isVisible() && control->isEnabled() &&
                 control->width() > 0 && control->height() > 0 &&
                 QRect(QPoint(), w->size()).contains(center());
        },
        qPrintable(control->objectName()));
    QTest::mouseMove(w, center());
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center());
  };
  auto files = [&](const QStringList &expected) {
    if (folder->property("busy").toBool() ||
        folder->property("refreshing").toBool() ||
        folder->property("location").toString() != "/work/home" ||
        !folder->property("filterError").toString().isEmpty())
      return false;
    QStringList actual;
    for (int i = 0; i < folder->rowCount(); ++i)
      actual << folder->index(i, 0).data(role).toUrl().fileName();
    actual.sort();
    return actual == expected;
  };
  const QStringList plain{"Ab", "ab", "cab"}, all{"Ab", "ab", "cab", "parts"};
  auto restored = [&] {
    return view->hasActiveFocus() && !needle->isVisible() &&
           !dialog->property("visible").toBool() && files(all);
  };
  QStringList expected, first, last;
  for (int i = 0; i <= 1000; ++i)
    expected << QString("file:///work/home/parts/%1-keep.txt")
                    .arg(i, 5, 10, QChar('0'));
  for (bool keyboard : {true, false}) {
    wait(restored, "fixture");
    key(Qt::Key_F, Qt::ControlModifier);
    wait([&] { return needle->hasActiveFocus(); }, "filter");
    for (char c : QByteArray("ab"))
      QTest::keyClick(w, c);
    wait([&] { return files(plain) && !toggle->property("checked").toBool(); },
         "both cases");
    if (keyboard) {
      key(Qt::Key_Tab);
      wait([&] { return reset && reset->hasActiveFocus(); }, "reset filter focus");
      key(Qt::Key_Tab);
      wait([&] { return toggle->hasActiveFocus(); }, "filter case focus");
    }
    for (bool sensitive : {true, false}) {
      if (keyboard)
        key(Qt::Key_Space);
      else
        click(toggle);
      wait(
          [&] {
            return (!keyboard || toggle->hasActiveFocus()) &&
                   toggle->property("checked").toBool() == sensitive &&
                   needle->property("text").toString() == "ab" &&
                   files(sensitive ? QStringList{"ab", "cab"} : plain);
          },
          "case rows");
    }
    if (keyboard) {
      key(Qt::Key_Tab);
      wait([&] { return mode->hasActiveFocus(); }, "mode focus");
    }
    for (int target : {1, 0}) {
      if (keyboard)
        key(Qt::Key_Space);
      else
        click(mode);
      auto popup = [&]() -> QObject * {
        auto value = mode->property("popup");
        if (auto *object = value.value<QObject *>())
          return object;
        return value.value<QJSValue>().toQObject();
      };
      wait([&] { return popup() && popup()->property("opened").toBool(); },
           "mode popup");
      if (keyboard) {
        key(target ? Qt::Key_Down : Qt::Key_Up);
        wait(
            [&] {
              return mode->property("highlightedIndex").toInt() == target;
            },
            "mode highlight");
        key(Qt::Key_Return);
      } else {
        // A visible popup can still be laying out the delegate list. Move the
        // pointer first and wait for the intended row to own the highlight.
        if (!w->grabWindow().save(QString("/work/mode-%1.png").arg(target)))
          std::exit(4);
        QPointer<QQuickItem> option;
        const auto label = target ? "Glob" : "Plain";
        auto center = [&] {
          return option->mapToScene(option->boundingRect().center()).toPoint();
        };
        wait(
            [&] {
              option =
                  choice(popup()->property("contentItem").value<QQuickItem *>(),
                         target, label);
              return option && option->window() == w &&
                     QRect(QPoint(), w->size()).contains(center());
            },
            "mode delegate");
        const auto pos = center();
        QSignalSpy activation(mode, SIGNAL(activated(int)));
        QTest::mouseMove(w, pos);
        wait(
            [&] {
              return option && option->property("hovered").toBool() &&
                     mode->property("highlightedIndex").toInt() == target &&
                     mode->property("currentIndex").toInt() == 1 - target &&
                     option->contains(option->mapFromScene(pos));
            },
            "mode hover before press");
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, pos);
        const bool pressed = option && option->property("pressed").toBool();
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, pos);
        fprintf(stderr, "mode pointer %s x=%d y=%d pressed=%d activated=%d\n",
                label, pos.x(), pos.y(), int(pressed), int(activation.count()));
        wait(
            [&] {
              return activation.isValid() && activation.size() == 1 &&
                     activation.first().first().toInt() == target;
            },
            "mode pointer activation");
      }
      wait(
          [&] {
            return !popup()->property("visible").toBool() &&
                   mode->property("currentIndex").toInt() == target &&
                   needle->property("text").toString() == "ab" &&
                   files(target ? QStringList{"Ab", "ab"} : plain);
          },
          "mode rows");
    }
    if (keyboard) {
      key(Qt::Key_Backtab, Qt::ShiftModifier);
      wait([&] { return toggle->hasActiveFocus(); }, "case focus restored");
      key(Qt::Key_Backtab, Qt::ShiftModifier);
      wait([&] { return reset && reset->hasActiveFocus(); }, "reset focus restored");
      key(Qt::Key_Backtab, Qt::ShiftModifier);
    } else
      click(needle);
    wait([&] { return needle->hasActiveFocus(); }, "return to filter");
    key(Qt::Key_Escape);
    wait(restored, "filter reset");
    key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
    wait(
        [&] {
          return dialog->property("opened").toBool() && query->hasActiveFocus();
        },
        "query");
    for (char c : QByteArray("keep.txt"))
      QTest::keyClick(w, c);
    key(Qt::Key_Return);
    auto page = [&](int index, QStringList &reference) {
      wait(
          [&] {
            if (search->property("busy").toBool() ||
                query->property("text").toString() != "keep.txt" ||
                !prev->isVisible() || !next->isVisible() ||
                prev->isEnabled() != (index == 1) ||
                next->isEnabled() != (index == 0) || !hits->isVisible())
              return false;
            const auto report = QJsonDocument::fromJson(
                                    search->property("snapshot").toByteArray())
                                    .object();
            const auto rows = report.value("rows").toArray();
            if (report.value("page").toInt(-1) != index ||
                report.value("pages").toInt() != 2 ||
                report.value("totalRows").toInt() != 1001 ||
                report.value("scanIncomplete").toBool() ||
                report.value("indexed") != QJsonValue(false) ||
                rows.size() != (index ? 1 : 1000) ||
                hits->property("count").toInt() != rows.size())
              return false;
            QVariant model = hits->property("model");
            if (model.metaType() == QMetaType::fromType<QJSValue>())
              model = model.value<QJSValue>().toVariant();
            const auto visible = model.toList();
            if (visible.size() != rows.size())
              return false;
            QStringList actual;
            for (int i = 0; i < rows.size(); ++i) {
              const auto uri = rows.at(i).toObject().value("uri").toString();
              if (uri.isEmpty() ||
                  visible.at(i).toMap().value("uri").toString() != uri)
                return false;
              actual << uri;
            }
            if (reference.isEmpty())
              reference = actual;
            return actual == reference;
          },
          index ? "last page" : "first page");
    };
    page(0, first);
    if (keyboard) {
      for (int i = 0; i < 20 && !next->hasActiveFocus(); ++i)
        key(Qt::Key_Tab);
      wait([&] { return next->hasActiveFocus(); }, "Tab to next");
      key(Qt::Key_Space);
    } else
      click(next);
    page(1, last);
    auto combined = first + last;
    combined.sort();
    if (combined != expected)
      std::exit(3);
    if (keyboard) {
      wait([&] { return prev->hasActiveFocus(); }, "last page focus");
      key(Qt::Key_Space);
    } else
      click(prev);
    page(0, first);
    if (keyboard)
      wait([&] { return next->hasActiveFocus(); }, "first page focus");
    key(Qt::Key_Escape);
    wait(restored, "search closed");
    fprintf(stderr,
            "PASS search-pages %s case glob reset 1000+1 return focus\n",
            keyboard ? "keyboard" : "pointer");
  }
  qApp->quit();
}
static void start() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
