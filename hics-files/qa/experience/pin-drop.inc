// QDrag transport loopback for the real local file delegate. Remote rows
// supply the classified URI directly so this test never contacts a server.
#include <QDrag>
static QQuickWindow *pinWindow;
static bool offered;
static QQuickItem *lookup(QQuickItem *p, const QString &name) {
  if (!p || !p->isVisible())
    return nullptr;
  if (p->objectName() == name)
    return p;
  for (auto *c : p->childItems())
    if (auto *hit = lookup(c, name))
      return hit;
  return nullptr;
}
static int hints(QQuickItem *root) {
  if (!root || !root->isVisible())
    return 0;
  int count = root->objectName() == "pinDropHint" ? 1 : 0;
  for (auto *c : root->childItems())
    count += hints(c);
  return count;
}
static void deliver(const QString &name, const QMimeData *mime,
                    Qt::DropActions actions) {
  auto w = pinWindow;
  auto list = lookup(w->contentItem(), "placesList");
  check(list, "list");
  QQuickItem *area = nullptr;
  check(QTest::qWaitFor(
            [&] {
              area = lookup(list, name);
              return area && area->isEnabled() && area->height() > 0;
            },
            3000),
        qPrintable(name));
  auto pos = area->mapToScene(area->boundingRect().center()).toPoint();
  if (!list->mapRectToScene(list->boundingRect()).contains(pos)) {
    fprintf(stderr, "invisible %s pos=%d,%d height=%.1f\n", qPrintable(name),
            pos.x(), pos.y(), list->height());
    w->grabWindow().save("/work/failure.png");
  }
  check(list->mapRectToScene(list->boundingRect()).contains(pos),
        "visible pin zone");
  const auto serial = w->property("dropSerial");
  QDragEnterEvent enter(pos, actions, mime, Qt::LeftButton, Qt::NoModifier);
  QCoreApplication::sendEvent(w, &enter);
  QDragMoveEvent move(pos, actions, mime, Qt::LeftButton, Qt::NoModifier);
  QCoreApplication::sendEvent(w, &move);
  if (!move.isAccepted()) {
    fprintf(stderr, "refused %s %d,%d\n", qPrintable(name), pos.x(), pos.y());
    w->grabWindow().save("/work/refused.png");
  }
  check(move.isAccepted(), "pin hover");
  check(hints(w->contentItem()) == 1, "one active hint");
  check(!lookup(list, "pinHeader-tags") && !lookup(list, "pinHeader-network"),
        "excluded");
  check(
      w->grabWindow().save("/work/" + QString(name).replace("/", "-") + ".png"),
      "hover frame");
  QDropEvent drop(pos, actions, mime, Qt::LeftButton, Qt::NoModifier);
  QCoreApplication::sendEvent(w, &drop);
  check(drop.isAccepted() && drop.dropAction() == Qt::CopyAction &&
            serial.isValid() && w->property("dropSerial") == serial,
        "no transfer");
}
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction) {
  const auto uri = QStringLiteral("file:///work/home/local");
  check(pinWindow && mimeData() &&
            mimeData()->urls() == QList<QUrl>{QUrl(uri)} &&
            pinWindow->property("draggedFolderUri") == uri,
        "source classification");
  offered = true;
  deliver("pinHeader-recent", mimeData(), actions);
  return Qt::CopyAction;
}
