#include "../choose-folder.hpp"
#include <QClipboard>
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
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
static QQuickItem *visibleItem(QQuickItem *root, const QString &name) {
  if (!root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto child : root->childItems())
    if (auto found = visibleItem(child, name))
      return found;
  return nullptr;
}
static void run(QQuickWindow *w, QAbstractItemModel *) {
  auto require = [&](bool ok, const char *text) {
    if (!ok) {
      fprintf(stderr, "FAIL compare %s\n", text);
      w->grabWindow().save("/work/failure.png");
      std::exit(1);
    }
  };
  auto wait = [&](auto condition, const char *text) {
    require(QTest::qWaitFor(condition, 10000), text);
  };
  auto frame = [&] {
    QSignalSpy spy(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return spy.count() > 0; }, "frame");
  };
  auto click = [&](QString name) {
    auto item = visibleItem(w->contentItem(), name);
    require(item && item->isVisible() && item->isEnabled(), qPrintable(name));
    const auto rect = item->mapRectToScene(item->boundingRect());
    require(QRectF(0, 0, w->width(), w->height()).contains(rect),
            "button bounds");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      rect.center().toPoint());
  };
  w->resize(1024, 720);
#include "checksums.inc"
#include "conflict-table.inc"
#include "usage.inc"
  if (qgetenv("CHECK_MODE").startsWith("duplicates")) {
    auto registry = w->findChild<QObject *>("actionRegistry");
    auto dialog = w->findChild<QObject *>("compareFolders");
    auto model = w->findChild<QObject *>("folderComparison");
    QVariant ok;
    require(dialog && model && registry &&
                QMetaObject::invokeMethod(
                    registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                    Q_ARG(QVariant, QVariant("findDuplicates"))) &&
                ok.toBool(),
            "duplicates command");
    wait([&] { return model->property("phase").toInt() == 2; },
         "duplicates ready");
    frame();
    auto page = dialog->property("pageData").value<QJSValue>();
    if (qgetenv("CHECK_MODE") == "duplicates-pages") {
      auto summary = visibleItem(w->contentItem(), "duplicateSummary");
      require(summary && summary->property("font").value<QFont>().pixelSize() == 26,
              "scaled duplicate summary");
      auto turn = [&](QString label, int offset) {
        auto find = [&](auto &&self, QQuickItem *item) -> QQuickItem * {
          if (!item->isVisible())
            return nullptr;
          if (item->property("text").toString() == label && item->isEnabled())
            return item;
          for (auto child : item->childItems())
            if (auto match = self(self, child))
              return match;
          return nullptr;
        };
        auto button = find(find, w->contentItem());
        require(button, "page button");
        auto point = button->mapToScene(button->boundingRect().center()).toPoint();
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
        wait([&] { return dialog->property("offset").toInt() == offset; }, "page turn");
        frame();
      };
      QSet<QString> paths;
      for (int target : {100, 0}) {
        QTest::keyClick(w, target ? Qt::Key_PageDown : Qt::Key_PageUp, Qt::AltModifier);
        wait([&] { return dialog->property("offset").toInt() == target; }, "duplicate paging");
      }
      for (int i = 0; i < 2; ++i) {
        auto rows = dialog->property("pageData").value<QJSValue>().property("rows");
        int count = rows.property("length").toInt();
        require(count == (i ? 9 : 100), "duplicate page size");
        auto header = dialog->property("visibleRows").value<QJSValue>().property(0);
        require(header.property("header").toBool() && header.property("paths").toInt() == 106,
                "continued group header");
        for (int j = 0; j < count; ++j)
          paths.insert(rows.property(j).property("path").toString());
        require(w->grabWindow().save(QString("/work/page%1.png").arg(i)), "page frame");
        turn(QCoreApplication::translate("CompareFolders", i ? "Previous" : "Next"), i ? 0 : 100);
      }
      require(paths.size() == 109 && paths.contains("member-103"), "unique paths");
      click("closeComparison");
      wait([&] { return !dialog->property("visible").toBool(); }, "dismiss pages");
      fprintf(stderr, "PASS compare duplicate pages 200%%\n");
      std::exit(0);
    }
    if (qgetenv("CHECK_MODE") == "duplicates-art") {
      require(page.property("sets").toInt() == 3, "image set");
      auto picture = [&](int set) {
        return visibleItem(w->contentItem(), "duplicateThumbnail" + QString::number(set));
      };
      wait([&] { return picture(1) && picture(1)->property("ready").toBool(); },
           "thumbnail ready");
      frame();
      auto image = w->grabWindow();
      require(image.save("/work/thumbnail.png"), "thumbnail frame");
      auto center = picture(1)->mapToScene(picture(1)->boundingRect().center());
      auto color = image.pixelColor((center * image.devicePixelRatio()).toPoint());
      require(color.green() > 180 && color.red() < 60 && color.blue() < 110,
              "thumbnail pixels");
      require(picture(2) && !picture(2)->property("ready").toBool(),
              "no image copied to text group");
      click("duplicateGroup1");
      frame();
      wait([&] { return picture(1) && picture(1)->property("ready").toBool(); },
           "collapsed group retains preview");
      click("closeComparison");
      wait([&] { return !dialog->property("visible").toBool(); }, "dismiss image");
      fprintf(stderr, "PASS compare duplicate thumbnail and fallback\n");
      std::exit(0);
    }
    require(page.property("sets").toInt() == 2 &&
                page.property("savings").toString() == "3" &&
                page.property("skipped").toInt() == 0 &&
                page.property("total").toInt() == 6,
            "duplicate accounting");
    QSet<QString> actual;
    for (int i = 0; i < 6; i++) {
      auto row = page.property("rows").property(i);
      auto path = row.property("path").toString();
      actual.insert(path);
      bool linked = path == "copy" || path == "link";
      bool empty = path == "kind" || path == "time" || path == "left";
      require(row.property("linked").toBool() == linked &&
                  row.property("paths").toInt() == 3 &&
                  row.property("copies").toInt() == (empty ? 3 : 2) &&
                  row.property("saving").toString() == (empty ? "0" : "3") &&
                  row.property("size").toString() == (empty ? "0" : "3") &&
                  row.property("set").toInt() == (empty ? 2 : 1),
              "group members");
    }
    require(actual == QSet<QString>{"kind", "time", "left", "nested/test",
                                    "copy", "link"},
            "exact names");
    auto countRows = [&] {
      return dialog->property("visibleRows").value<QJSValue>().property("length").toInt();
    };
    require(countRows() == 8, "two group headers and six names");
    require(w->grabWindow().save("/work/groups.png"), "group frame");
    click("duplicateGroup1");
    wait([&] { return countRows() == 5; }, "fold first group");
    frame();
    require(dialog->property("visibleRows").value<QJSValue>()
                .property(1).property("set").toInt() == 2,
            "second group preserved");
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return countRows() == 8; }, "keyboard expand");
    frame();
    w->resize(640, 480);
    frame();
    require(visibleItem(w->contentItem(), "duplicateSummary") &&
                !visibleItem(w->contentItem(), "compareBytes"),
            "duplicate controls");
    require(w->grabWindow().save("/work/duplicates.png"), "duplicate frame");
    const auto mode = qgetenv("CHECK_MODE");
    if (mode != "duplicates") {
      const bool newest = mode != "duplicates-old";
      const auto original = QStringLiteral("/work/home/nested/test");
      const auto copy = QStringLiteral("/work/home/copy");
      const auto link = QStringLiteral("/work/home/link");
      auto intact = [&] {
        return QFile::exists(original) && QFile::exists(copy) && QFile::exists(link);
      };
      click("keepOldest1");
      frame();
      click("backToGroups");
      frame();
      require(intact(), "back without moving files");
      click(newest ? "keepNewest1" : "keepOldest1");
      frame();
      auto review = dialog->property("visibleRows").value<QJSValue>();
      require(review.property("length").toInt() == 3 && intact(),
              "only requested group before confirmation");
      for (int i = 0; i < 3; ++i) {
        auto row = review.property(i);
        require(row.property(newest ? "newest" : "oldest").toBool() ==
                    (row.property("linked").toBool() == newest),
                "nanosecond order and aliases");
      }
      QSet<QString> fills;
      for (int i = 0; i < 3; ++i) {
        auto line = visibleItem(w->contentItem(), "comparisonRow" + QString::number(i));
        require(line, "visible review row");
        auto badge = visibleItem(line, "comparisonState");
        require(badge && badge->x() + badge->width() < line->width() &&
                    badge->y() > 0 && badge->y() + badge->height() < line->height(),
                "decision badge inset on all edges");
        auto fill = badge->property("background").value<QObject *>();
        require(fill, "decision surface");
        fills.insert(fill->property("color").toString());
      }
      require(fills.size() == 2, "distinct keep and trash surfaces");
      require(w->grabWindow().save("/work/review.png"), "review frame");
      if (mode == "duplicates-stale") {
        QFile changed(copy);
        require(changed.open(QIODevice::WriteOnly) && changed.write("xyz") == 3,
                "change keeper");
        changed.close();
      }
      click("confirmDuplicateTrash");
      if (mode == "duplicates-stale") {
        wait([&] { return model->property("phase").toInt() == 6; }, "reject change");
        require(intact(), "preserve all after change");
      } else {
        wait([&] { return !dialog->property("visible").toBool() &&
                          QFile::exists(original) != newest &&
                          QFile::exists(copy) == newest && QFile::exists(link) == newest; },
             "move only reviewed names");
        QFile keeper(newest ? copy : original);
        require(keeper.open(QIODevice::ReadOnly) && keeper.readAll() == "aaa",
                "preserve keeper contents");
      }
      fprintf(stderr, "PASS compare duplicate review %s\n", mode.constData());
      std::exit(0);
    }
    click("closeComparison");
    wait([&] { return !dialog->property("visible").toBool(); }, "dismiss");
    fprintf(
        stderr,
        "PASS compare duplicates hardlinks zero size exact groups readonly\n");
    qApp->quit();
    return;
  }
  QTest::keyClick(w, Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  QObject *right = nullptr;
  wait(
      [&] {
        right = w->findChild<QObject *>("folderModelSecondary");
        return right && !right->property("busy").toBool();
      },
      "split");
  require(
      QMetaObject::invokeMethod(right, "openDirectory",
                                Q_ARG(QString, QString("file:///work/right"))),
      "open right");
  wait(
      [&] {
        return !right->property("busy").toBool() &&
               right->property("location").toString().endsWith("/right");
      },
      "right");
  auto registry = w->findChild<QObject *>("actionRegistry");
  QVariant success;
  require(registry &&
              QMetaObject::invokeMethod(
                  registry, "dispatch", Q_RETURN_ARG(QVariant, success),
                  Q_ARG(QVariant, QVariant("compareFolders"))) &&
              success.toBool(),
          "registry");
  auto dialog = w->findChild<QObject *>("compareFolders");
  auto model = w->findChild<QObject *>("folderComparison");
  require(dialog && model, "objects");
  auto done = [&] { return model->property("phase").toInt() == 2; };
  auto rows = [&] {
    return dialog->property("pageData").value<QJSValue>().property("rows");
  };
  auto has = [&](QString path, QString state) {
    auto list = rows();
    for (int i = 0; i < list.property("length").toInt(); i++) {
      auto row = list.property(i);
      if (row.property("path").toString() == path &&
          row.property("state").toString() == state)
        return true;
    }
    return false;
  };
  wait(done, "metadata");
#include "update.inc"
  frame();
  auto verifyTable = [&] {
    auto *view = visibleItem(w->contentItem(), "comparisonResults");
    auto *left = visibleItem(w->contentItem(), "comparisonLeftRoot");
    auto *rightRoot = visibleItem(w->contentItem(), "comparisonRightRoot");
    auto plain = [](QQuickItem *cell) {
      return cell->property("text").toString().remove(QChar(0x2066))
          .remove(QChar(0x2068)).remove(QChar(0x2069));
    };
    require(view && left && rightRoot && plain(left).contains("/work/home") &&
                plain(rightRoot).contains("/work/right") &&
                !plain(left).contains("file://") && !plain(rightRoot).contains("file://"),
            "visible local folder headings");
    if (qgetenv("CHECK_MODE") == "compare-rtl")
      require(QGuiApplication::layoutDirection() == Qt::RightToLeft, "RTL direction");
    if (qgetenv("CHECK_MODE") == "compare-scale")
      require(left->property("font").value<QFont>().pixelSize() == 26, "scaled heading");
    const auto list = rows();
    const auto labels = dialog->property("labels").value<QJSValue>();
    for (int i = 0; i < list.property("length").toInt(); ++i) {
      require(view->setProperty("currentIndex", i), "select row");
      frame();
      auto *row = visibleItem(view, "comparisonRow" + QString::number(i));
      require(row, "row delegate");
      auto *a = visibleItem(row, "comparisonLeftName");
      auto *b = visibleItem(row, "comparisonRightName");
      auto *state = visibleItem(row, "comparisonState");
      auto code = list.property(i).property("state").toString();
      auto path = list.property(i).property("path").toString();
      auto label = labels.property(code).toString();
      require(a && b && state && !label.isEmpty() && plain(state).contains(label) &&
                  plain(a) == (code == "right" ? QString("—") : path) &&
                  plain(b) == (code == "left" ? QString("—") : path) &&
                  plain(state).contains("→") == (code == "left") &&
                  plain(state).contains("←") == (code == "right"), "three column content");
      auto box = [](QQuickItem *i) { return i->mapRectToScene(i->boundingRect()); };
      wait([&] { return view->height() >= row->height() &&
                  box(view).adjusted(-1, -1, 1, 1).contains(box(row)); },
              "current result fully visible");
      require(box(a).left() == box(left).left() && box(b).left() == box(rightRoot).left() &&
                  box(a).right() <= box(state).left() && box(state).right() <= box(b).left() &&
                  box(state).height() <= row->height() && box(b).right() <= box(view).right(),
              "aligned comparison columns");
    }
    view->setProperty("currentIndex", 0);
    frame();
  };
  verifyTable();
  require(has("nested/test", "metadata") && has("time", "time") &&
              has("kind", "type") && has("size", "size"),
          "metadata states");
  click("compareBytes");
  wait(done, "content");
  frame();
  require(has("nested/test", "bytes") && has("denied", "unknown") &&
              has("nested/loop", "unknown") && has("sparse", "equal"),
          "byte states");
  verifyTable();
  require(w->grabWindow().save("/work/compare.png"), "save");
  for (int n = 1; n < 5; n++) {
    click("comparisonFilter" + QString::number(n));
    frame();
    const auto list = rows();
    require(list.property("length").toInt() > 0, "nonempty");
    for (int i = 0; i < list.property("length").toInt(); i++) {
      const QString state = list.property(i).property("state").toString();
      require(n == 1   ? state == "left"
              : n == 2 ? state == "right"
              : n == 3
                  ? QStringList{"type", "time", "size", "bytes"}.contains(state)
                  : state == "unknown",
              "filter");
    }
  }
  w->resize(640, 480);
  frame();
  verifyTable();
  require(w->grabWindow().save("/work/narrow.png"), "narrow");
  click("compareBytes");
  require(model->property("phase").toInt() == 1, "running");
  frame();
  click("cancelComparison");
  frame();
  require(model->property("phase").toInt() == 0 &&
              rows().property("length").toInt() == 0,
          "cancelled");
  click("closeComparison");
  wait([&] { return !dialog->property("visible").toBool(); }, "close");
  fprintf(stderr, "PASS compare metadata bytes filters unavailable symlink "
                  "cancel readonly\n");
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
