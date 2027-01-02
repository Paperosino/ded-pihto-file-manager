#include <QClipboard>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static void probe(QQuickWindow *w, QQuickItem *view) {
  auto *input = w->findChild<QQuickItem *>("searchQuery");
  auto *list = w->findChild<QQuickItem *>("searchResults");
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *model = w->findChild<QObject *>("indexedSearch");
  auto *preview = w->findChild<QObject *>("quickView");
  auto *copy = w->findChild<QQuickItem *>("copySearchResult");
  auto *open = w->findChild<QQuickItem *>("openSearchResult");
  auto *reveal = w->findChild<QQuickItem *>("revealSearchResult");
  if (!input || !list || !dialog || !preview || !model || !copy || !open ||
      !reveal)
    qFatal("Missing action controls");
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 6000)) {
      fprintf(stderr, "FAIL %s focus=%s preview=%d uri=%s body=%s ready=%d\n",
              label,
              w->activeFocusItem()
                  ? qPrintable(w->activeFocusItem()->objectName())
                  : "-",
              preview->property("visible").toBool(),
              qPrintable(preview->property("entryUri").toString()),
              qPrintable(preview->property("bodyText").toString()),
              dialog->property("actionsReady").toBool());
      fprintf(stderr, "clipboard=%s error=%s\n",
              qPrintable(QGuiApplication::clipboard()->text()),
              qPrintable(view->property("activeDirectoryModel")
                             .value<QObject *>()
                             ->property("clipboardError")
                             .toString()));
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << input->property("text") << list->property("count")
                  << list->property("currentIndex")
                  << preview->property("bodyText") << copy->property("text")
                  << model->property("snapshot").toString().left(300);
      w->grabWindow().save("/work/fail.png");
      std::exit(1);
    }
  };
  auto point = [](QQuickItem *i) {
    return i->mapToScene(i->boundingRect().center()).toPoint();
  };
  auto click = [&](QQuickItem *i) {
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, point(i));
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, point(i));
  };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto show = [&] {
    QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
    wait(
        [&] {
          return dialog->property("opened").toBool() && input->hasActiveFocus();
        },
        "show");
    input->setProperty("text", "needle");
    key(Qt::Key_Return);
    wait(
        [&] {
          return list->property("count") == 2 && copy->isEnabled() &&
                 copy->isVisible() && open->isVisible() && reveal->isVisible();
        },
        "query");
    list->forceActiveFocus();
    key(Qt::Key_Down);
    wait([&] { return list->property("currentIndex") == 1; }, "select second");
  };
  const bool ru = qgetenv("LANG").startsWith("ru");
  if (ru)
    w->setWidth(660);
  show();
  const QString path = "/work/home/a/b/needle 8.txt";
  const auto uri = QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded);
  wait(
      [&] {
        return copy->property("text") == (ru ? "Копировать путь" : "Copy path");
      },
      "path label");
  list->forceActiveFocus();
  key(Qt::Key_Space);
  wait(
      [&] {
        return preview->property("opened").toBool() &&
               preview->property("entryUri") == uri &&
               preview->property("bodyText").toString().contains("preview H08");
      },
      "preview");
  if (preview->property("canBrowse").toBool())
    qFatal("Preview joined pane");
  key(Qt::Key_Escape);
  wait(
      [&] {
        return !preview->property("visible").toBool() &&
               list->hasActiveFocus() && list->property("currentIndex") == 1 &&
               input->property("text") == "needle";
      },
      "restore");
  auto rect = [](QQuickItem *i) {
    return i->mapRectToScene(i->boundingRect());
  };
  for (auto *i : {open, reveal, copy})
    if (!QRectF(QPointF(), w->size()).contains(rect(i)) || i->height() < 44)
      qFatal("Action outside viewport %s x=%.1f y=%.1f w=%.1f h=%.1f window=%dx%d", qPrintable(i->objectName()),rect(i).x(),rect(i).y(),rect(i).width(),i->height(),w->width(),w->height());
  if (rect(open).intersects(rect(reveal)) ||
      rect(reveal).intersects(rect(copy)) || rect(open).intersects(rect(copy)))
    qFatal("Overlapping search actions");
  click(copy);
  wait([&] { return QGuiApplication::clipboard()->text() == path; },
       "copy path");
  if (!w->grabWindow().save("/work/actions.png"))
    std::exit(1);
  // Replace the result while the pointer is down. No backend has to connect.
  auto replace = [&](QString address, bool directory) {
    QJsonObject row{{"uri", address},
                    {"name", "sample"},
                    {"directory", directory},
                    {"folder", "provider"},
                    {"size", "0"}};
    const auto json =
        QJsonDocument(QJsonObject{{"rows", QJsonArray{row}}}).toJson();
    if (!model->setProperty("snapshot", QString::fromUtf8(json)))
      qFatal("Cannot replace results");
  };
  const auto down = point(open);
  QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, down);
  wait([&] { return open->property("pressed").toBool(); }, "armed");
  replace("file:///work/home/a", true);
  QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, down);
  if (!dialog->property("opened").toBool() ||
      dialog->property("opening").value<QJSValue>().isObject())
    qFatal("stale open");
  const QString remote = "sftp://example.invalid/team/a%20b%2Fc";
  replace(remote, false);
  wait(
      [&] {
        return copy->property("text") ==
               (ru ? "Копировать адрес" : "Copy address");
      },
      "provider label");
  click(copy);
  wait([&] { return QGuiApplication::clipboard()->text() == remote; },
       "provider address");
  replace("file:///work/home/a", true);
  click(open);
  wait(
      [&] {
        return !dialog->property("visible").toBool() &&
               view->property("activeLocation") == "/work/home/a";
      },
      "open directory");
  show();
  click(reveal);
  wait(
      [&] {
        return !dialog->property("visible").toBool() &&
               view->property("activeDirectoryModel")
                       .value<QObject *>()
                       ->property("selectionLeadUri") == uri;
      },
      "reveal");
  fprintf(
      stderr,
      "PASS search actions preview resume copy stale provider open reveal\n");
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
