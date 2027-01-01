#include <QDesktopServices>
#include <QDir>
#include <QTest>

static QUrl opened;
bool QDesktopServices::openUrl(const QUrl &url) {
  if (!opened.isEmpty())
    std::exit(19);
  opened = url;
  return true;
}
#include <QDragEnterEvent>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>

static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int step = 0;
    static QMimeData mime;
    auto mode = qEnvironmentVariable("CASE");
    const bool stale = mode == "stale";
    const bool web = mode == "http" || mode == "https" || mode == "mixed" ||
                     mode == "credentials";
    // The historical ctrl/shift/link cases deliberately target Trash.
    const bool paired = mode == "file-copy" || mode == "file-move" ||
                        mode == "file-link";
    const bool trash =
        !paired && !stale && !web && mode != "same" && mode != "cross";
    const QString expected =
        paired ? mode.mid(5) : (mode == "same" ? "move" : "copy");
    const QUrl link((mode == "http" ? "http" : "https") +
                    QString("://example.invalid/a%20b?q=123"));
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool() ||
          !model->property("count").toInt())
        continue;
      auto *area =
          w->findChild<QQuickItem *>(trash ? "trashButton" : "fileDropTarget");
      if (!area || !area->isVisible())
        continue;
      auto pos = area->mapToScene(area->boundingRect().center());
      static QPointF pinned;
      if (stale) {
        if (!step) {
          if (model->property("count").toInt() != 3)
            return;
          auto *list = w->findChild<QQuickItem *>("listViewport");
          QQuickItem *first = nullptr;
          if (!list ||
              !QMetaObject::invokeMethod(list, "itemAtIndex",
                                         Q_RETURN_ARG(QQuickItem *, first),
                                         Q_ARG(int, 0)) ||
              !first)
            return;
          pinned =
              first->mapToScene(QPointF(90, first->height() / 2)).toPoint();
        }
        pos = pinned;
      }
      const Qt::DropActions actions =
          Qt::CopyAction | Qt::MoveAction | Qt::LinkAction;
      Qt::KeyboardModifiers mods;
      if (mode == "ctrl" || mode == "link" || mode == "file-copy" ||
          mode == "file-link")
        mods |= Qt::ControlModifier;
      if (mode == "shift" || mode == "link" || mode == "file-move" ||
          mode == "file-link")
        mods |= Qt::ShiftModifier;
      if (step == 0) {
        mime.setUrls({QUrl::fromLocalFile(qEnvironmentVariable("SRC"))});
        if (web) {
          if (mode == "mixed")
            mime.setUrls(
                {link, QUrl::fromLocalFile(qEnvironmentVariable("SRC"))});
          else if (mode == "credentials")
            mime.setUrls({QUrl("https://name@example.invalid/file")});
          else
            mime.setUrls({link});
        }
        QDragEnterEvent enter(pos, actions, &mime, Qt::LeftButton, mods);
        QCoreApplication::sendEvent(w, &enter);
        QDragMoveEvent move(pos, actions, &mime, Qt::LeftButton, mods);
        QCoreApplication::sendEvent(w, &move);
        ++step;
        return;
      }
      if (step == 1) {
        if (!trash && area->property("pending").toBool())
          return;
        if (stale) {
          w->grabWindow().save(qEnvironmentVariable("D") + "/target.png");
          if (!area->property("destination").toString().endsWith("/aaa") ||
              !QDir().rmdir(QDir::homePath() + "/aaa"))
            std::exit(11);
          step = 9;
          return;
        }
        if (!web && !trash &&
            area->property("mode").toString() != expected) {
          fprintf(stderr, "unexpected mode %s\n",
                  qPrintable(area->property("mode").toString()));
          std::exit(5);
        }
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/hover.png"))
          std::exit(6);
        QDropEvent drop(pos, actions, &mime, Qt::LeftButton, mods);
        QCoreApplication::sendEvent(w, &drop);
        if (web) {
          if (drop.isAccepted() || !opened.isEmpty())
            std::exit(12);
          step = 8;
          return;
        }
        if (!drop.isAccepted() || drop.dropAction() != Qt::CopyAction) {
          fprintf(stderr, "rejected %s\n", qPrintable(mode));
          std::exit(7);
        }
        if (paired)
          qInfo() << "FileDrop accepted CopyAction, requested" << expected;
        ++step;
        return;
      }
      if (step == 9) {
        if (model->property("count").toInt() != 2)
          return;
        QDragMoveEvent move(pos, actions, &mime, Qt::LeftButton, mods);
        QCoreApplication::sendEvent(w, &move);
        step = 10;
        return;
      }
      if (step == 10) {
        if (area->property("pending").toBool())
          return;
        QDropEvent drop(pos, actions, &mime, Qt::LeftButton, mods);
        QCoreApplication::sendEvent(w, &drop);
        if (drop.isAccepted() || !area->property("invalidated").toBool())
          std::exit(13);
        QCoreApplication::quit();
        return;
      }
      if (step == 11) {
        if (w->findChild<QQuickItem *>("openWebDownload")->isVisible())
          std::exit(18);
        QCoreApplication::quit();
        return;
      }
      if (step == 8) {
        auto *button = w->findChild<QQuickItem *>("openWebDownload");
        if (!button || !opened.isEmpty())
          std::exit(14);
        if (mode == "mixed" || mode == "credentials") {
          if (button->isVisible())
            std::exit(15);
        } else {
          if (!button->isVisible() ||
              !w->grabWindow().save(qEnvironmentVariable("D") + "/offer.png"))
            std::exit(16);
          QTest::mouseMove(
              w, button->mapToScene(button->boundingRect().center()).toPoint());
          QTest::mouseClick(
              w, Qt::LeftButton, Qt::NoModifier,
              button->mapToScene(button->boundingRect().center()).toPoint());
          if (opened != link)
            std::exit(17);
          step = 11;
          return;
        }
        QCoreApplication::quit();
        return;
      }
      auto dst =
          trash ? qEnvironmentVariable("D") + "/data/Trash/files/payload.txt"
                : QDir::homePath() + "/payload.txt";
      if (paired) {
        if (w->property("transferJobsIdle").toBool() && QFileInfo::exists(dst) &&
            model->property("count").toInt() == 2)
          QCoreApplication::quit();
        return;
      }
      if (!model->property("trashing").toBool() && QFileInfo::exists(dst) &&
          (mode == "cross" ||
           !QFileInfo::exists(qEnvironmentVariable("SRC")))) {
        QCoreApplication::quit();
        return;
      }
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
