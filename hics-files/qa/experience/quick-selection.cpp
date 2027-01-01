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
#include <QTest>
#include <QTimer>
#include <sys/stat.h>

static void probe(QQuickWindow *w, QQuickItem *view) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *popup = w->findChild<QObject *>("quickView");
  auto *prev = item("quickViewPrevious"), *next = item("quickViewNext"),
       *slide = item("quickSlide"), *body = item("quickViewText");
  if (!popup || !prev || !next || !body || !slide)
    qFatal("Missing controls");
  int count = QDir("/work/home").entryList({"*.txt"}, QDir::Files).size();
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    fprintf(
        stderr,
        "FAIL %s count=%d row=%d name=%s text=%s focus=%d prev=%d next=%d\n",
        reason, count, view->property("currentIndex").toInt(),
        qPrintable(popup->property("entryName").toString()),
        qPrintable(body->property("text").toString()), body->hasActiveFocus(),
        prev->isEnabled(), next->isEnabled());
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto click = [&](QQuickItem *i) {
    check(i->isVisible(), "hidden control");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
  int role = folder->roleNames().key("name", -1);
  check(role >= 0, "name role");
  QStringList names;
  for (int n = 0; n < count; ++n) {
    auto name = folder->index(n, 0)
                    .data(role)
                    .toString()
                    .remove(QChar(0x2068))
                    .remove(QChar(0x2069));
    check(!names.contains(name) && QFile::exists("/work/home/" + name),
          "unique file");
    names.append(name);
  }

  const auto mode = qgetenv("MODE"), change = qgetenv("CHANGE");
  const bool tree = mode == "tree";
  if (!tree && change == "hover") {
    const auto findRow = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (node->isVisible() && node->property("entryUri").toString().endsWith("/" + names[0])
          && node->property("toolsReady").isValid())
        return node;
      for (auto *child : node->childItems())
        if (auto *found = self(self, child))
          return found;
      return nullptr;
    };
    QQuickItem *row = nullptr;
    check(QTest::qWaitFor([&] { return (row = findRow(findRow, view)); }), "visible row");
    auto *name = row->findChild<QQuickItem *>("rowNameSlot");
    auto *type = row->findChild<QQuickItem *>("fileType");
    check(name && type && type->isVisible(), "detail cells");
    const auto bounds = [](QQuickItem *i) { return i->mapRectToScene(i->boundingRect()); };
    const auto before = bounds(type);
    const auto cursor = row->mapToScene(QPointF(55, row->height() / 2)).toPoint();
    QTest::mouseMove(w, cursor);
    QQuickItem *strip = nullptr;
    check(QTest::qWaitFor([&] {
      strip = row->findChild<QQuickItem *>("hoverStrip");
      return strip && strip->isVisible();
    }), "hover actions");
    check(bounds(name).contains(bounds(strip).center()) &&
              bounds(strip).right() <= bounds(name).right() &&
              !bounds(strip).contains(cursor) && bounds(type) == before &&
              !bounds(strip).intersects(before), "action space");
    auto *tip = row->findChild<QObject *>("entryMetadataTip");
    check(tip && QTest::qWaitFor([&] { return tip->property("opened").toBool(); }),
          "metadata tooltip");
    auto *bg = tip->property("background").value<QQuickItem *>();
    auto *fg = tip->property("contentItem").value<QQuickItem *>();
    check(bg && fg && bg->property("color").value<QColor>().lightness() <
                          fg->property("color").value<QColor>().lightness(), "dark tooltip");
    check(w->grabWindow().save("/work/hover.png"), "capture");
    fprintf(stderr, "PASS quick selection list hover\n");
    qApp->quit();
    return;
  }
  if (tree) {
    QTest::keyClick(w, Qt::Key_4, Qt::ControlModifier);
    check(QTest::qWaitFor([&] {
            return item("treeViewport") &&
                   item("treeViewport")->property("count").toInt() == 10;
          }),
          "tree ready");
    auto rows = item("treeViewport")->property("rows").value<QJSValue>();
    for (int i = 0; i < 10; ++i)
      names[i] = rows.property(i).property("name").toString();
  }
  QStringList expected;
  auto path = [](QString name) { return "/work/home/" + name; };
  auto selected = [&] {
    QString json;
    if (!QMetaObject::invokeMethod(
            folder, tree ? "treeSelectedUrisJson" : "selectedUrisJson",
            Q_RETURN_ARG(QString, json)))
      return false;
    QStringList actual;
    for (auto uri : QJsonDocument::fromJson(json.toUtf8()).array())
      actual.append(QUrl(uri.toString()).fileName());
    return actual.size() == expected.size() &&
           QSet<QString>(actual.begin(), actual.end()) ==
               QSet<QString>(expected.begin(), expected.end());
  };
  key(Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_Space, Qt::ShiftModifier | Qt::ControlModifier);
  for (int n = 1; n < 9; ++n) {
    QTest::keyClick(w, Qt::Key_Down, Qt::ControlModifier);
    if (n == 1 || n == 4 || n == 8) {
      expected.append(names[n]);
      QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier);
      check(selected(), "sparse selection");
    }
  }
  auto *position = item("quickViewPosition");
  check(position, "selection position");
  auto at = [&](int pos) {
    const auto pattern = qgetenv("HICS_FM_UI_LANGUAGE") == "ru"
                             ? QString("Выбранные · %1 из %2")
                             : QString("Selected · %1 of %2");
    const auto label = pattern.arg(pos + 1).arg(expected.size());
    check(QTest::qWaitFor(
              [&] {
                auto *flight = popup->property("flight").value<QObject *>();
                return flight && !flight->property("running").toBool() &&
                       popup->property("opened").toBool() &&
                       popup->property("entryName").toString() ==
                           expected[pos] &&
                       popup->property("previewPosition").toInt() == pos &&
                       position->isVisible() &&
                       position->property("text").toString() == label &&
                       body->isVisible() &&
                       body->property("text").toString().contains(
                           "sample-" + expected[pos].first(1) + " ") &&
                       prev->isEnabled() == (pos > 0) &&
                       next->isEnabled() == (pos < expected.size() - 1) &&
                       selected();
              },
              6500),
          "preview subset");
  };
  key(Qt::Key_Space);
  at(2);
  if (change == "keep") {
    auto *menu = w->findChild<QObject *>("quickSlideMenu");
    click(item("quickSlideOptions"));
    check(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "selected settings");
    auto *scope = item("quickSlideScope");
    check(scope &&
              scope->property("text").toString() ==
                  (qgetenv("HICS_FM_UI_LANGUAGE") == "ru" ? "Выбранные объекты"
                                                          : "Selected items"),
          "selected mode");
    click(scope);
    check(QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }),
          "scope choice");
    click(slide);
    at(0);
    click(slide);
    check(!popup->property("playing").toBool(), "selected stop");
    key(Qt::Key_Right);
  } else
    key(Qt::Key_Left);
  at(1);
  check(w->grabWindow().save("/work/middle.png"), "capture");
  if (change == "remove") {
    check(QFile::remove(path(expected.takeAt(1))), "external delete");
    check(QTest::qWaitFor([&] { return folder->rowCount() == 9 && selected(); },
                          10000),
          "remove reconciled");
    at(1);
  }
  click(prev);
  at(0);
  key(Qt::Key_Left);
  at(0);
  for (int i = 1; i < expected.size(); ++i) {
    click(next);
    at(i);
  }
  key(Qt::Key_Escape);
  check(QTest::qWaitFor(
            [&] { return !popup->property("visible").toBool() && selected(); }),
        "close");
  auto *copyButton = item("copyToButton");
  check(copyButton && copyButton->isEnabled(), "copy to action");
  if (copyButton->isVisible()) {
    click(copyButton);
  } else {
    click(item("toolbarMore"));
    auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
    check(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "overflow opened");
    auto selected = [&] {
      auto *list = menu->property("contentItem").value<QQuickItem *>();
      auto *row =
          list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
      return row && row->property("text") == copyButton->property("text");
    };
    for (int i = 0; i <= menu->property("count").toInt() && !selected(); ++i)
      QTest::keyClick(w, Qt::Key_Down);
    check(selected(), "copy command reachable in overflow");
    QTest::keyClick(w, Qt::Key_Return);
  }
  QObject *copy = nullptr;
  check(QTest::qWaitFor([&] {
    copy = w->findChild<QObject *>("copyToPicker");
    return copy && copy->property("opened").toBool();
  }), "copy destination picker");
  const auto sources =
      QJsonDocument::fromJson(copy->property("sourcesJson").toString().toUtf8())
          .array();
  check(sources.size() == expected.size(), "count");
  for (auto source : sources) {
    auto obj = source.toObject();
    auto local = QUrl(obj["uri"].toString()).toLocalFile();
    struct stat st{};
    check(expected.removeOne(QFileInfo(local).fileName()) &&
              local == path(QFileInfo(local).fileName()) &&
              ::stat(QFile::encodeName(local).constData(), &st) == 0 &&
              obj["identity"].toObject()["inode"].toString() ==
                  QString::number(st.st_ino),
          "URI and inode");
  }
  key(Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !copy->property("visible").toBool(); }),
        "cancel copy to");
  fprintf(stderr, "PASS quick selection %s %s\n", mode.constData(),
          change.constData());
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
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir("/work/home").entryList({"*.txt"}, QDir::Files).size())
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
