#include <QElapsedTimer>
#include <QDir>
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
        if (mode == "temporary" || mode == "notice-temporary") {
          auto *action = findItem(w->contentItem(), "extractTemporaryAction");
          if (!action || !m->property("fuseUnavailable").toBool())
            return;
          for (auto *parent = action; parent; parent = parent->parentItem())
            if (parent->opacity() < 0.999)
              return;
          if (QFile::exists("/dev/fuse") ||
              !action->property("text").toString().contains("без FUSE"))
            std::exit(41);
          if (!w->grabWindow().save(qEnvironmentVariable("D") + "/menu.png"))
            std::exit(42);
          if (click("extractTemporaryAction"))
            ++stage;
          return;
        }
        if (click("extractHereAction"))
          ++stage;
      } else {
        if (mode.startsWith("notice-")) {
            #include "notice.inc"
            return;
        }
        auto *panel = findItem(w->contentItem(), "extractionPanel");
        if (!panel)
          return;
        auto *status = findItem(panel, "extractStatus");
        if (!status)
          return;
        auto label = status->property("text").toString();
        fprintf(stderr, "%d %s\n", stage, qPrintable(label));
        auto save = [&](QString name) {
          if (!w->grabWindow().save(qEnvironmentVariable("D") + "/" + name +
                                    ".png"))
            std::exit(30);
        };
        if (mode == "temporary") {
          if (stage == 3 && label == "Распаковка завершена.") {
            if (findItem(w->contentItem(), "extractTemporaryAction"))
              return;
            save("ready");
            if (click("openTemporaryExtraction"))
              ++stage;
          } else if (stage == 4 && m->property("location").toString().startsWith("/var/tmp/hics-extract-")) {
            if (m->property("totalCount").toInt() != 2)
              std::exit(43);
            save("opened");
            ++stage;
            QCoreApplication::quit();
          }
          return;
        }
        if (mode == "legacy") {
          if (stage == 6 && label == "Распаковка завершена.") {
            if (findItem(panel, "archivePassword"))
              std::exit(53);
            QCoreApplication::quit();
            return;
          }
          auto *field = findItem(panel, "archivePassword");
          if (stage == 5) {
            if (!field || field->property("length").toInt() != 7)
              std::exit(52);
            auto *button = findItem(panel, "archiveUnlock");
            if (!button || !button->isEnabled() || button->width() < 1)
              return;
            save("masked");
            if (click("archiveUnlock")) ++stage;
            return;
          }
          if (!field || !field->hasActiveFocus() || stage > 4)
            return;
          if (!label.contains("ZipCrypto слабо защищает") ||
              (stage == 4 && !label.startsWith("Неверный пароль")) ||
              QFile::exists("/work/home/bundle") ||
              field->property("echoMode").toInt() != 2 ||
              !field->property("text").toString().isEmpty())
            std::exit(51);
          save(stage == 3 ? "challenge" : "retry");
          // Grabbing a frame can finish the selection popup's exit animation.
          // Do not send even fixture credentials to an unexpected focus owner.
          if (!field->hasActiveFocus() || w->activeFocusItem() != field)
            std::exit(56);
          if (field->property("canUndo").toBool())
            std::exit(53);
          QTest::keyClick(w, Qt::Key_Z, Qt::ControlModifier);
          if (!field->property("text").toString().isEmpty())
            std::exit(54);
          const QByteArray input(stage == 3 ? "kzvwx" : "qxzkmpv");
          for (char key : input) {
            if (w->activeFocusItem() != field)
              std::exit(56);
            QTest::keyClick(w, key);
          }
          const auto display = field->property("displayText").toString();
          if (display.size() != input.size() ||
              display != QString(input.size(), field->property("passwordCharacter").toString().at(0)) ||
              field->property("passwordMaskDelay").toInt() != 0)
            std::exit(55);
          if (stage == 3)
            QTest::keyClick(w, Qt::Key_Return);

          ++stage;
          return;
        }
        if (mode == "navigation") {
          if (stage == 3 && (findItem(w->contentItem(), "extractHereAction") ||
                             label.split(" ").value(1).toInt() < 150))
            return;
          if (stage == 3 && label.startsWith("Распаковка ")) {
            if (!findItem(panel, "extractStop"))
              std::exit(31);
            if (click("upButton"))
              ++stage;
          } else if (stage == 4 && m->property("location").toString() ==
                                       qEnvironmentVariable("D")) {
            if (!findItem(panel, "extractStop"))
              std::exit(32);
            save("running");
            ++stage;
          } else if (stage == 5 && label == "Распаковка завершена.") {
            save("complete");
            qApp->quit();
          }
        } else if (mode == "cancel") {
          if (stage == 3 && label.startsWith("Распаковка ") &&
              click("extractStop"))
            ++stage;
          else if (stage == 4 && label == "Распаковка отменена." &&
                   click("extractUndo"))
            ++stage;
          else if (stage == 5 && label.contains("перемещён в корзину"))
            qApp->quit();
        } else {
          if (stage == 3 && label == "Повреждено записей: 3" &&
              click("extractDetails"))
            ++stage;
          else if (stage == 4) {
            auto *issues = findItem(panel, "extractIssues");
            if (!issues || issues->property("count").toInt() != 3)
              return;
            QStringList visible;
            auto *content =
                issues->property("contentItem").value<QQuickItem *>();
            if (!content)
              return;
            for (auto *child : content->childItems()) {
              const QString name = child->property("text").toString();
              if (!name.isEmpty() && child->isVisible())
                visible << name;
            }
            for (int i = 1; i <= 3; ++i)
              if (!visible.join(",").contains(QString("bad%1.txt").arg(i)))
                std::exit(33);
            save("details");
            if (click("extractUndo"))
              ++stage;
          } else if (stage == 5 && label.contains("перемещён в корзину"))
            qApp->quit();
        }
      }
      return;
    }
  });
  timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(run)
