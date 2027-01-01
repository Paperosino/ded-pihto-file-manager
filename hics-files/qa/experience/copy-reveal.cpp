#include "../choose-folder.hpp"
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

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *dialog = w->findChild<QObject *>("copyDialog");
  auto *job = w->findChild<QObject *>("copyJob");
  auto *field = item("copyDestinationPath");
  if (!dialog || !job || !field)
    qFatal("missing copy controls");
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    qWarning() << reason << field->property("text")
               << dialog->property("conflictsLeft")
               << job->property("conflictExceptions")
               << dialog->property("decisionNotice")
               << dialog->property("visible") << w->activeFocusItem();
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto press = [&](const char *id) {
    QQuickItem *i = nullptr;
    check(QTest::qWaitFor([&] {
            i = item(id);
            return i && i->isVisible() && i->isEnabled();
          }),
          id);
    i->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto *command = item("copyToButton");
  check(command && QTest::qWaitFor([&] { return command->isEnabled(); }),
        "copy command available");
  if (command->isVisible()) {
    press("copyToButton");
  } else {
    press("toolbarMore");
    auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
    check(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "overflow opened");
    auto selected = [&] {
      auto *list = menu->property("contentItem").value<QQuickItem *>();
      auto *row =
          list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
      return row && row->property("text") == command->property("text");
    };
    for (int i = 0; i <= menu->property("count").toInt() && !selected(); ++i)
      QTest::keyClick(w, Qt::Key_Down);
    check(selected(), "copy command reachable in overflow");
    QTest::keyClick(w, Qt::Key_Return);
  }
  check(QTest::qWaitFor([&] { return dialog->property("opened").toBool(); }),
        "opened");
  auto enter = [&](QString text) {
    check(chooseFolder(w,field,text),"choose folder");
    check(QTest::qWaitFor([&]{return field->property("text")==text;}),"confirmed folder");
  };
  auto wait = [&](int n, const char *why) {
    check(QTest::qWaitFor([&] {
            return dialog->property("visible").toBool() &&
                   dialog->property("conflictsLeft").toInt() == 2 &&
                   QJsonDocument::fromJson(
                       job->property("conflictExceptions").toByteArray())
                           .array()
                           .size() == n;
          }),
          why);
  };
  enter("/work/out");
  const bool journal = qgetenv("REVEAL_MODE") == "background-journal";
  if (journal || qgetenv("REVEAL_MODE") == "background") {
    auto snapshot = [&] {
      return QJsonDocument::fromJson(job->property("snapshot").toByteArray())
          .object();
    };
    auto busy = [&] { return job->property("busy").toBool(); };
    auto visible = [&] { return dialog->property("visible").toBool(); };
    auto *restore = item("copyRestore");
    check(restore, "restore control");
    check(QTest::qWaitFor([&] {
            return field->property("text") == "/work/out" &&
                   item("copyStart") && item("copyStart")->isEnabled();
          }),
          "destination");
    press("copyStart");
    check(busy(), "copy started");
    press("copyMinimize");
    check(QTest::qWaitFor(
              [&] { return !visible() && restore->isVisible() && busy(); }),
          "running hidden");
    auto files = [] {
      return QDir("/work/out").entryList({"*.txt"}, QDir::Files).size();
    };
    const auto before = files();
    check(QTest::qWaitFor(
              [&] { return files() > before && !visible() && busy(); }, 15000),
          "published while hidden");
    qInfo() << "hidden count" << before << files();
    check(QTest::qWaitFor(
              [&] {
                return !busy() && job->property("hasReport").toBool() &&
                       snapshot()["phase"].toInt() == 3;
              },
              45000),
          "terminal report");
    const auto result = snapshot();
    qInfo() << "terminal" << result["phase"] << result["copied"]
            << result["failed"] << result["error"];
    check(!visible() && restore->isVisible() &&
              restore->property("symbol") == "warning" &&
              result["phase"].toInt() == 3 && result["copied"].toInt() == 512 &&
              result["failed"].toInt() == 1 && files() == 512 &&
              !QFile::exists("/work/out/denied.txt"),
          "hidden failure");
    for (int i = 0; i < 512; i++) {
      QFile f(QString("/work/out/%1.txt").arg(i));
      check(f.open(QIODevice::ReadOnly) &&
                f.readAll() == "payload-" + QByteArray::number(i),
            "copied bytes");
    }
    press("copyRestore");
    check(QTest::qWaitFor([&] { return dialog->property("opened").toBool(); }),
          "details reopened");
    if (journal) {
      QTest::keyClick(w, Qt::Key_Escape);
      check(QTest::qWaitFor([&] { return !visible() && !restore->isVisible(); }),
            "dismiss finished card");
      press("recoveryButton");
      press("lastCopyReportButton");
      qInfo() << "opened from operation journal";
    } else {
      press("copyCompletedReport");
    }
    check(QTest::qWaitFor([&] {
            auto *report = w->findChild<QObject *>("copyReportDialog");
            return report && report->property("opened").toBool();
          }),
          "report opened");
    press("viewCopyReportResults");
    press("copyReportProblems");
    auto *results = item("copyReportResults");
    const QString reason =
        qgetenv("HICS_FM_UI_LANGUAGE") == "ru"
            ? QStringLiteral("Недостаточно прав для копирования.")
            : QStringLiteral("You do not have permission to copy this item.");
    auto rendered = [&](auto &&self, QQuickItem *node,
                        const QString &text) -> bool {
      if (!node->isVisible() || !node->opacity())
        return false;
      if (node->property("text")
                  .toString()
                  .remove(QChar(0x2068))
                  .remove(QChar(0x2069)) == text &&
          results->boundingRect().contains(
              node->mapRectToItem(results, node->boundingRect())))
        return true;
      for (auto *child : node->childItems())
        if (self(self, child, text))
          return true;
      return false;
    };
    check(results && QTest::qWaitFor([&] {
            const auto rows = QJsonDocument::fromJson(
                                  job->property("reportPage").toByteArray())
                                  .object()["rows"]
                                  .toArray();
            if (rows.size() != 1 || !results->isVisible())
              return false;
            const auto row = rows.first().toObject();
            return row["status"] == "error" &&
                   row["uri"].toString().endsWith("/denied.txt") &&
                   !row["detail"].toString().isEmpty() &&
                   rendered(rendered, results, "denied.txt") &&
                   rendered(rendered, results, reason);
          }),
          "error identity and reason");
    check(w->grabWindow().save("/work/problem.png"), "capture error");
    fprintf(stderr,
            "PASS copy reveal background 512 copied one visible error\n");
    qApp->quit();
    return;
  }
  wait(0, "initial");
  press("copyCompare");
  press("copyPairDecision");
  wait(1, "first");
  auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
  const auto mode = qgetenv("REVEAL_MODE");
  if (mode == "changed") {
    bool ok = false;
    check(QMetaObject::invokeMethod(folder, "openDirectory",
                                    Q_RETURN_ARG(bool, ok),
                                    Q_ARG(QString, QString("/work/other"))) &&
              ok,
          "navigate");
    check(QTest::qWaitFor([&] {
            return !folder->property("busy").toBool() &&
                   folder->property("location") == "/work/other";
          }),
          "changed");
  }
  const auto prior = folder->property("location");
  check(!item("copyRevealPublished")->isVisible(), "premature");
  press("copyStart");
  check(QTest::qWaitFor([&] {
          return !job->property("busy").toBool() &&
                 item("copyCompletedReport")->isVisible() &&
                 item("copyRevealPublished")->isVisible();
        }),
        "actions");
  check(folder->property("location") == prior, "automatic navigation");
  auto contents = [](QString file) {
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
  };
  QDir out("/work/out");
  auto names = out.entryList(QDir::Files);
  check(names.size() == 4 && contents(out.filePath("a.txt")) == "out-a" &&
            contents(out.filePath("b.txt")) == "out-b" &&
            contents(out.filePath("c.txt")) == "home-c",
        "originals");
  names.removeAll("a.txt");
  names.removeAll("b.txt");
  names.removeAll("c.txt");
  check(names.size() == 1 &&
            QString::fromUtf8(contents(out.filePath(names.first()))) ==
                "home-" + names.first().left(1),
        "renamed");
  if (mode == "narrow")
    w->resize(480, 600);
  auto bounds = [&](const char *id) {
    auto *button = item(id);
    return button->mapRectToScene(button->boundingRect());
  };
  check(QTest::qWaitFor([&] {
          auto show = bounds("copyRevealPublished"),
               report = bounds("copyCompletedReport");
          QRectF window(0, 0, w->width(), w->height());
          return dialog->property("opened").toBool() && show.height() >= 44 &&
                 report.height() >= 44 && window.contains(show) &&
                 window.contains(report) && !show.intersects(report) &&
                 !show.intersects(bounds("copyStart"));
        }),
        "action layout");
  w->grabWindow().save("/work/actions.png");
  if (mode == "report") {
    press("copyCompletedReport");
    check(QTest::qWaitFor([&] {
            auto *i = item("viewCopyReportResults");
            return i && i->isVisible();
          }) &&
              folder->property("location") == prior,
          "report only");
  } else {
    press("copyRevealPublished");
    QString selection;
    auto selected = [&] {
      if (!QMetaObject::invokeMethod(folder, "selectedSourcesJson",
                                     Q_RETURN_ARG(QString, selection)))
        return false;
      return !dialog->property("visible").toBool() &&
             folder->property("location") == "/work/out" &&
             !folder->property("busy").toBool() &&
             QJsonDocument::fromJson(selection.toUtf8()).array().size() == 2;
    };
    if (!QTest::qWaitFor(selected)) {
      qWarning() << folder->property("location") << selection
                 << job->property("snapshot");
      check(false, "selection");
    }
    names.append("c.txt");
    for (auto src : QJsonDocument::fromJson(selection.toUtf8()).array()) {
      auto o = src.toObject();
      auto path = QUrl(o["uri"].toString()).toLocalFile();
      struct stat st{};
      check(QFileInfo(path).path() == out.path() &&
                names.removeOne(QFileInfo(path).fileName()) &&
                ::stat(QFile::encodeName(path).constData(), &st) == 0 &&
                o["identity"].toObject()["inode"].toString() ==
                    QString::number(st.st_ino),
            "exact selection");
    }
    w->grabWindow().save("/work/revealed.png");
  }
  fprintf(stderr, "PASS copy reveal %s\n", mode.constData());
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
