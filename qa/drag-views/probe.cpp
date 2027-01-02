#include <QDrag>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

// Inspect the native offer before a platform plugin takes ownership.
static void fail(const char *msg) {
  fprintf(stderr, "%s\n", msg);
  std::exit(5);
}
static bool offered;
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction preferred) {
  if (qEnvironmentVariable("CASE") == "search" &&
      (actions != Qt::CopyAction || preferred != Qt::CopyAction))
    fail("search must offer copy only");
  auto expected = QUrl::fromLocalFile(QDir::homePath() + "/needle #1.txt");
  offered = mimeData() && mimeData()->hasFormat("text/uri-list") &&
            mimeData()->urls() == QList<QUrl>{expected};
  return Qt::IgnoreAction;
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
static QQuickItem *firstRow(QQuickItem *view) {
  QQuickItem *first = nullptr;
  if (view)
    QMetaObject::invokeMethod(view, "itemAtIndex",
                              Q_RETURN_ARG(QQuickItem *, first), Q_ARG(int, 0));
  return first;
}
static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int step = 0;
    static QPoint dest;
    static QString previous;
    static bool activated = false;
    const bool search = qEnvironmentVariable("CASE") == "search";
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool() ||
          model->property("count").toInt() != 3)
        continue;
      auto *root = w->contentItem();
      if (step == 0) {
        step++;
        if (search) {
          auto *dialog = w->findChild<QObject *>("searchDialog");
          auto *view = w->findChild<QObject *>("folderView");
          if (!dialog || !view ||
              !QMetaObject::invokeMethod(
                  dialog, "showFor", Q_ARG(QVariant, QVariant::fromValue(view)),
                  Q_ARG(QVariant, QStringLiteral("needle"))))
            fail("search route");
        } else
          QTest::keyClick(w, Qt::Key_3, Qt::ControlModifier);
        return;
      }
      if (search) {
        if (step == 1) {
          auto *hit = findItem(root, "searchResult-0");
          if (!hit)
            return;
          auto start = hit->mapToScene(hit->boundingRect().center()).toPoint();
          dest = start + QPoint(100, 0);
          ++step;
          QTest::mouseMove(w, start);
          QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
          QTest::mouseMove(w, start + QPoint(30, 0));
          QTest::mouseMove(w, dest);
          return;
        }
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, dest);
        if (!offered)
          fail("missing real file URI");
        puts("PASS search file URI");
        QCoreApplication::quit();
        return;
      }
      auto *left = findItem(root, "columnsList-0");
      auto *row = firstRow(left);
      if (!row)
        return;
      if (step == 1) {
        step++;
        QTest::mouseClick(
            w, Qt::LeftButton, Qt::NoModifier,
            row->mapToScene(row->boundingRect().center()).toPoint());
        return;
      }
      auto *right = findItem(root, "columnsList-1");
      auto *first = firstRow(right);
      if (!first || right->property("count").toInt() != 3)
        return;
      auto *a = left->property("model").value<QObject *>();
      auto *b = right->property("model").value<QObject *>();
      QString selected;
      if (!a || !b ||
          !QMetaObject::invokeMethod(a, "selectedUrisJson",
                                     Q_RETURN_ARG(QString, selected)))
        fail("model");
      if (step == 2) {
        if (!activated) {
          activated = true;
          QTest::mouseClick(
              w, Qt::LeftButton, Qt::NoModifier,
              first->mapToScene(first->boundingRect().center()).toPoint());
          return;
        }
        previous = selected;
        int h = first->height();
        auto start =
            right->mapToScene(QPointF(right->width() - 45, h / 2)).toPoint();
        dest = left->mapToScene(QPointF(90, h * 2.5)).toPoint();
        ++step;
        QTest::mouseMove(w, start);
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
        QTest::mouseMove(w, start + QPoint(-40, h));
        QTest::mouseMove(w, dest);
        return;
      }
      if (step == 3) {
        auto *band = findItem(right, "columnSelectionBand");
        if (!band || band->x() != 0 || band->width() <= 0 ||
            band->width() > right->width() ||
            !w->grabWindow().save(qEnvironmentVariable("D") + "/band.png"))
          fail("band geometry");
        ++step;
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, dest);
        return;
      }
      if (selected != previous || b->property("selectedCount").toInt() != 3 ||
          findItem(right, "columnSelectionBand"))
        fail("selection changed across columns");
      puts("PASS Miller band");
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(220);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
