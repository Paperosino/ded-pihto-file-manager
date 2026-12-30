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
    auto *i = item(id);
    check(i &&
              QTest::qWaitFor([&] { return i->isVisible() && i->isEnabled(); }),
          id);
    i->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  press("copyToButton");
  check(QTest::qWaitFor([&] { return field->isVisible(); }), "open");
  auto enter = [&](QString text) {
    field->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(text);
    QCoreApplication::sendEvent(field, &ime);
    check(field->property("text") == text, "address");
    QTest::keyClick(w, Qt::Key_Return);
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
