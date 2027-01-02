#include <QDrag>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QString folder;
static void fail(const char *msg) {
  fprintf(stderr, "%s\n", msg);
  std::exit(5);
}
// Intercept only the platform handoff. The application's QDrag and MIME data
// are real.
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction preferred) {
  if (actions != Qt::CopyAction || preferred != Qt::CopyAction ||
      !mimeData()->hasFormat("text/uri-list") ||
      mimeData()->urls().size() != 100)
    fail("invalid offer");
  QSet<QString> seen;
  for (const auto &url : mimeData()->urls()) {
    const QString path = url.toLocalFile();
    QFileInfo info(path);
    if (folder.isEmpty())
      folder = info.absolutePath();
    if (!url.isLocalFile() || folder != info.absolutePath() ||
        !folder.startsWith(qEnvironmentVariable("D") + "/cache/") ||
        !info.isFile() || info.isSymLink())
      fail("not private local files");
    bool ok = false;
    int index = info.fileName().mid(8, 3).toInt(&ok);
    QFile file(path);
    if (!ok || index >= 100 || !file.open(QIODevice::ReadOnly) ||
        file.readAll() != "verified-" + QByteArray::number(index))
      fail("wrong bytes");
    seen.insert(path);
  }
  if (seen.size() != 100)
    fail("missing members");
  return qEnvironmentVariable("CASE") == "copy" ? Qt::CopyAction
                                                : Qt::IgnoreAction;
}
static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int step = 0;
    static QPoint dest;
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool() ||
          model->property("sorting").toBool())
        continue;
      int count = model->property("count").toInt();
      if (step == 0 && count == 1) {
        ++step;
        QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
        QTest::keyClick(w, Qt::Key_Home);
        QTest::keyClick(w, Qt::Key_Return);
        return;
      }
      if (count != 100)
        continue;
      if (qEnvironmentVariable("CASE") == "external") {
        if (step == 1) {
          ++step;
          QTest::keyClick(w, Qt::Key_Home);
          QTest::keyClick(w, Qt::Key_Return);
          return;
        }
        auto *chooser = w->findChild<QObject *>("applicationChooser");
        if (!chooser || !chooser->property("visible").toBool())
          return;
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/chooser.png"))
          fail("chooser frame");
        puts("PASS archive external chooser");
        QCoreApplication::quit();
        return;
      }
      if (step == 1) {
        ++step;
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        return;
      }
      if (step == 2) {
        if (model->property("selectedCount").toInt() != 100)
          fail("select all");
        auto *list = w->findChild<QQuickItem *>("listViewport");
        QQuickItem *first = nullptr;
        if (!list ||
            !QMetaObject::invokeMethod(list, "itemAtIndex",
                                       Q_RETURN_ARG(QQuickItem *, first),
                                       Q_ARG(int, 0)) ||
            !first)
          fail("missing row");
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/archive.png"))
          fail("frame");
        QPoint start =
            first->mapToScene(QPointF(90, first->height() / 2)).toPoint();
        dest = start + QPoint(100, 0);
        ++step;
        QTest::mouseMove(w, start);
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
        QTest::mouseMove(w, start + QPoint(35, 0));
        QTest::mouseMove(w, dest);
        ++step;
        return;
      }
      if (step == 4) {
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, dest);
        if (folder.isEmpty() || QFileInfo::exists(folder))
          fail("offer missing or leaked");
        printf("PASS archive drag %s\n",
               qPrintable(qEnvironmentVariable("CASE")));
        QCoreApplication::quit();
        return;
      }
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
