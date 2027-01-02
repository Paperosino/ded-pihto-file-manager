#include <QJsonDocument>
#include <QJsonObject>
#include <cstdio>
#include <QDrag>
#include <QDragEnterEvent>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static QQuickWindow *window;
static bool offered;
static void check(bool ok, const char *reason) {
  if (!ok) {
    std::fprintf(stderr, "drag %s: %s\n", qgetenv("CASE").constData(), reason);
    std::exit(19);
  }
}
static QQuickItem *findItem(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *found = findItem(child, name))
      return found;
  return nullptr;
}
// Loop the real QMimeData through the window's receiver without a compositor.
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction) {
  auto expected =
      QUrl::fromLocalFile(qEnvironmentVariable("D") + "/scope/needle #1.txt");
  if (!mimeData() || !mimeData()->hasFormat("text/uri-list") ||
      mimeData()->urls() != QList<QUrl>{expected})
    std::exit(11);
  const auto scenario = qEnvironmentVariable("CASE");
  const bool trash = scenario == "search-trash" || scenario == "local-trash";
  const bool local = scenario.startsWith("local-");
  const bool reject = trash && !local;
  if (!scenario.isEmpty()) {
    const auto copyOnly = window->property("dragCopyOnly");
    const auto owner = window->property("dragWriteOwner").value<QObject *>();
    check(copyOnly.isValid() && copyOnly.toBool() == !local &&
              owner == (local ? window->findChild<QObject *>("folderModel") : nullptr),
          "drag permission not bound to the source model");
  }
  check(!offered && actions == Qt::CopyAction, "unexpected native drag offer");
  offered = true;
  auto *area = findItem(window->contentItem(), trash ? "trashButton" :
                        scenario.isEmpty() ? "fileDropTarget" : "placeDrop-home");
  const auto modifier = scenario.isEmpty() ? Qt::ControlModifier : Qt::ShiftModifier;
  if (!area)
    std::exit(12);
  QEventLoop loop;
  QTimer poll;
  int phase = 0;
  QObject::connect(&poll, &QTimer::timeout, &loop, [&] {
    if (!area->isEnabled())
      return;
    auto pos = area->mapToScene(area->boundingRect().center());
    if (!phase) {
      QDragEnterEvent enter(pos, actions, mimeData(), Qt::LeftButton,
                            modifier);
      QCoreApplication::sendEvent(window, &enter);
      QDragMoveEvent move(pos, actions, mimeData(), Qt::LeftButton,
                          modifier);
      QCoreApplication::sendEvent(window, &move);
      if (reject)
        check(!move.isAccepted(), "Trash accepted a read-only source on hover");
      phase++;
      return;
    }
    if (area->property("pending").toBool())
      return;
    if (!trash && !scenario.isEmpty()) {
      const auto actual = area->property("mode").toString();
      if (actual != (local ? "move" : "copy"))
        qCritical() << scenario << "unexpected hover mode" << actual
                    << area->property("reason");
      check(actual == (local ? "move" : "copy"), "incorrect Shift policy");
    }
    const auto serial = window->property("dropSerial");
    QDropEvent drop(pos, actions, mimeData(), Qt::LeftButton,
                    modifier);
    QCoreApplication::sendEvent(window, &drop);
    if (reject) {
      check(!drop.isAccepted() && serial.isValid() && window->property("dropSerial") == serial,
            "Trash queued or acknowledged a read-only source");
    } else
      check(drop.isAccepted() && drop.dropAction() == Qt::CopyAction,
            "drop not acknowledged by Copy transport");
    loop.quit();
  });
  poll.start(100);
  loop.exec();
  return reject ? Qt::IgnoreAction : Qt::CopyAction;
}
static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int stage = 0;
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool())
        continue;
      const auto scenario = qEnvironmentVariable("CASE");
      const bool local = scenario.startsWith("local-");
      if (stage == 6) {
        const auto src = qEnvironmentVariable("D") + "/scope/needle #1.txt";
        const auto dst = scenario.endsWith("-trash")
                           ? qEnvironmentVariable("D") + "/data/Trash/files/needle #1.txt"
                           : QDir::homePath() + "/needle #1.txt";
        if (!w->property("transferJobsIdle").toBool() || model->property("trashing").toBool())
          return;
        auto *job = w->findChild<QObject *>("pasteJob");
        check(job, "missing paste job");
        const auto report = QJsonDocument::fromJson(
            job->property("snapshot").toString().toUtf8()).object();
        if (!report.value("error").toString().isEmpty()) {
          w->grabWindow().save(qEnvironmentVariable("D") + "/failed.png");
          check(false, "paste job reported an error after accepting the drop");
        }
        if (scenario != "search-trash" && !QFileInfo::exists(dst))
          return;
        if (local && QFileInfo::exists(src))
          return;
        check(offered && QFileInfo::exists(src) == !local, "source lifetime mismatch");
        QCoreApplication::quit();
        return;
      }
      if (!model->property("count").toInt())
        continue;
      window = w;
      if (!stage) {
        ++stage;
        if (local) {
          const auto scope = QUrl::fromLocalFile(qEnvironmentVariable("D") + "/scope")
                                 .toString(QUrl::FullyEncoded);
          check(QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, scope)),
                "local scope navigation");
          return;
        }
        QTest::keyClick(w, Qt::Key_Home);
        QTest::keyClick(w, Qt::Key_Return);
        return;
      }
      if (stage == 1) {
        auto *list = w->findChild<QQuickItem *>("listViewport");
        const auto location = model->property("location").toString();
        const bool arrived = local ? location.endsWith("/scope") : location.startsWith("search://");
        if (!list || !arrived ||
            model->property("count").toInt() != 1)
          return;
        QQuickItem *hit = nullptr;
        if (!QMetaObject::invokeMethod(list, "itemAtIndex",
                                       Q_RETURN_ARG(QQuickItem *, hit),
                                       Q_ARG(int, 0)) || !hit)
          return;
        if (findItem(w->contentItem(), "searchResult-0"))
          std::exit(14);
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/smart.png"))
          std::exit(15);
        if (!scenario.isEmpty()) {
          check(model->property("volumeReadOnly").toBool() == !local, "wrong backend mode");
          auto start = hit->mapToScene(QPointF(90, hit->height() / 2)).toPoint();
          stage = 4; // QDrag::exec spins a nested loop.
          QTest::mouseMove(w, start);
          QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
          QTest::mouseMove(w, start + QPoint(40, 0));
          QTest::mouseMove(w, start + QPoint(100, 0));
          QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, start + QPoint(100, 0));
          check(offered, "no native offer from row");
          stage = 6;
          return;
        }
        const QString home = QUrl::fromLocalFile(qEnvironmentVariable("D") + "/home")
                                 .toString(QUrl::FullyEncoded);
        QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, home));
        ++stage;
        return;
      }
      if (stage == 2) {
        if (model->property("location").toString().startsWith("search://") ||
            model->property("count").toInt() != 1)
          return;
        auto *dialog = w->findChild<QObject *>("searchDialog");
        auto *view = w->findChild<QObject *>("folderView");
        if (!dialog || !view)
          return;
        const QString query = QUrl::fromLocalFile(qEnvironmentVariable("D") + "/home/test.hicsquery")
                                  .toString(QUrl::FullyEncoded);
        QMetaObject::invokeMethod(dialog, "showPortable",
                                  Q_ARG(QVariant, QVariant::fromValue(view)),
                                  Q_ARG(QVariant, query));
        ++stage;
        return;
      }
      if (stage == 3) {
        auto *hit = findItem(w->contentItem(), "searchResult-0");
        if (!hit)
          return;
        auto *dialog = w->findChild<QObject *>("searchDialog");
        if (!dialog ||
            dialog->property("portableTitle").toString() != "My results" ||
            findItem(w->contentItem(), "searchResult-1"))
          std::exit(14);
        auto start = hit->mapToScene(hit->boundingRect().center()).toPoint();
        stage = 5;
        QTest::mouseMove(w, start);
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
        QTest::mouseMove(w, start + QPoint(40, 0));
        QTest::mouseMove(w, start + QPoint(100, 0));
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier,
                            start + QPoint(100, 0));
        return;
      }
      if (stage == 5 &&
          QFileInfo::exists(QDir::homePath() + "/needle #1.txt") &&
          model->property("selectedCount").toInt() == 1) {
        QCoreApplication::quit();
        return;
      }
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(run)
