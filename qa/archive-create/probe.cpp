#include <QDir>
#include <QElapsedTimer>
#include <QAccessible>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static QQuickItem *findItem(QQuickItem *item, const QString &name) {
  if (!item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *hit = findItem(child, name))
      return hit;
  return nullptr;
}
static void checkOptions(QQuickItem *item, QRectF bounds) {
  if (!item->isVisible())
    return;
  auto text = item->property("text").toString();
  if (text.contains("парол", Qt::CaseInsensitive) ||
      text.contains("password", Qt::CaseInsensitive) ||
      item->property("echoMode").isValid())
    std::exit(11);
  if (auto *a = QAccessible::queryAccessibleInterface(item);
      a && a->role() == QAccessible::CheckBox)
    std::exit(12);
  if (!text.isEmpty() &&
      !bounds.contains(item->mapRectToScene(item->boundingRect())))
    std::exit(13);
  for (auto *c : item->childItems())
    checkOptions(c, bounds);
}
static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int stage = 0;
    static const auto mode = qEnvironmentVariable("CASE");
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QObject *>("folderModel");
      if (!m || m->property("busy").toBool() ||
          !m->property("totalCount").toInt())
        continue;
      auto click = [&](QString name) {
        auto *b = findItem(w->contentItem(), name);
        if (!b || !b->isEnabled() || b->width() < 1)
          return false;
        auto pt = b->mapToScene(b->boundingRect().center()).toPoint();
        QTest::mouseMove(w, pt);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pt);
        return true;
      };
      if (stage == 0) {
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        ++stage;
      } else if (stage == 1) {
        if (m->property("selectedCount").toInt() && click("selectionButton"))
          ++stage;
      } else if (stage == 2) {
        if (click("createTarAction"))
          ++stage;
      } else if (stage == 3) {
        auto *dialog = w->findChild<QObject*>("tarDialog");
        if (!dialog || !dialog->property("opened").toBool()) return;
        auto *body = findItem(w->contentItem(), "tarOptions");
        if (!body)
          return;
        auto *destination = findItem(body, "archiveOutputDirectory");
        auto parts = QDir::homePath().split('/');
        for (auto &part : parts)
          if (!part.isEmpty())
            part = QChar(0x2068) + part + QChar(0x2069);
        const auto expected = QChar(0x2066) + parts.join('/') + QChar(0x2069);
        if (!destination || !destination->property("text").toString().endsWith(expected))
          std::exit(29);
        auto bounds =
            body->mapRectToScene(body->boundingRect()).adjusted(-2, -2, 2, 2);
        if (!QRectF(0, 0, w->width(), w->height()).contains(bounds))
          std::exit(14);
        checkOptions(body, bounds);
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/dialog.png"))
          std::exit(15);
        if (mode == "cancel") {
          auto *cancel = findItem(body, "tarCancel");
          if (!cancel || !cancel->hasActiveFocus()) std::exit(28);
          QTest::keyClick(w, Qt::Key_Escape);
          ++stage;
          return;
        }
        if (mode == "replace") {
          if (!QFile::rename("a.txt", "original"))
            std::exit(16);
          QFile other("a.txt");
          if (!other.open(QFile::NewOnly | QFile::WriteOnly) ||
              other.write("replacement") != 11)
            std::exit(17);
        }
        if (mode == "conflict" || mode == "part") {
          QFile other(mode == "part" ? "a.txt.tar.part" : "a.txt.tar");
          if (!other.open(QFile::NewOnly | QFile::WriteOnly) ||
              other.write("keep") != 4)
            std::exit(18);
        }
        if (click("tarConfirm"))
          ++stage;
      } else {
        if (qEnvironmentVariableIsSet("TAR_BUS")) {
          #include "notice.inc"
          return;
        }
        auto *notice = findItem(w->contentItem(), "tarNotice");
        if (!notice)
          return;
        auto text = notice->property("text").toString();
        if (text.startsWith("Создаётся"))
          return;
        fprintf(stderr, "%s\n", qPrintable(text));
        if (!text.contains(mode == "replace"    ? "не подтверждено"
                           : mode == "conflict" ? "уже существует"
                                                : "архив создан"))
          std::exit(19);
        qApp->quit();
        return;
      }
      fprintf(stderr, "stage %d selection %d\n", stage,
              m->property("selectedCount").toInt());
      return;
    }
  });
  timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(run)
