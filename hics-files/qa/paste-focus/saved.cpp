#include <QDrag>
#include <QDragEnterEvent>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static QQuickWindow *window;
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
  auto *area = window->findChild<QQuickItem *>("fileDropTarget");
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
                            Qt::ControlModifier);
      QCoreApplication::sendEvent(window, &enter);
      QDragMoveEvent move(pos, actions, mimeData(), Qt::LeftButton,
                          Qt::ControlModifier);
      QCoreApplication::sendEvent(window, &move);
      phase++;
      return;
    }
    if (area->property("pending").toBool())
      return;
    QDropEvent drop(pos, actions, mimeData(), Qt::LeftButton,
                    Qt::ControlModifier);
    QCoreApplication::sendEvent(window, &drop);
    if (!drop.isAccepted())
      std::exit(13);
    loop.quit();
  });
  poll.start(100);
  loop.exec();
  return Qt::CopyAction;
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
      if (!model || model->property("busy").toBool() ||
          !model->property("count").toInt())
        continue;
      window = w;
      if (!stage) {
        ++stage;
        QTest::keyClick(w, Qt::Key_Home);
        QTest::keyClick(w, Qt::Key_Return);
        return;
      }
      if (stage == 1) {
        auto *list = w->findChild<QQuickItem *>("listViewport");
        if (!list || !model->property("location").toString().startsWith("search://") ||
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
