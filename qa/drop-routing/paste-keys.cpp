// REQ-KBD-001. Read state only. The application owns the clipboard and focus.
#include <QClipboard>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void paste(QQuickWindow *window, QQuickItem *view, QObject *model) {
  const auto mode = qEnvironmentVariable("CASE");
  auto key = [window](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(window, k, m);
  };
  auto wait = [&](const char *stage, auto ready) {
    if (!QTest::qWaitFor(ready, 5000)) {
      qCritical() << "FAIL keyboard paste" << mode << stage
                  << window->activeFocusItem() << model->property("location");
      std::exit(1);
    }
  };
  auto open = [&](const QByteArray &path) {
    key(Qt::Key_L, Qt::ControlModifier);
    wait("address", [&] {
      auto *focus = window->activeFocusItem();
      return focus && focus->objectName() == "addressField";
    });
    for (char c : path)
      QTest::keyClick(window, c);
    key(Qt::Key_Return);
    wait("directory", [&] {
      return view->hasActiveFocus() && !model->property("busy").toBool() &&
             !model->property("refreshing").toBool() &&
             model->property("location").toString() ==
                 QString::fromLatin1(path) &&
             model->property("count").toInt() == 1;
    });
  };
  const auto src = qgetenv("SRC");
  open(src.left(src.lastIndexOf('/')));
  key(Qt::Key_A, Qt::ControlModifier);
  wait("selection",
       [&] { return view->property("selectionCount").toInt() == 1; });
  key(mode == "move" ? Qt::Key_X : Qt::Key_C, Qt::ControlModifier);
  wait("clipboard", [&] {
    auto *mime = QGuiApplication::clipboard()->mimeData();
    return mime && mime->urls() ==
                       QList<QUrl>{QUrl::fromLocalFile(QString::fromUtf8(src))};
  });
  if (mode == "move") {
    for (auto path : {"/work/home/anchor", "/work/home"}) {
      key(Qt::Key_Up, Qt::AltModifier);
      wait("ancestor", [&] {
        return view->hasActiveFocus() && !model->property("busy").toBool() &&
               !model->property("refreshing").toBool() &&
               model->property("location").toString() == path &&
               model->property("count").toInt() ==
                   (path == QString("/work/home") ? 1 : 2);
      });
    }
  } else {
    open("/work/home");
  }
  wait("paste enabled",
       [&] { return view->property("pasteEnabled").toBool(); });
  if (mode == "link") {
    key(Qt::Key_V, Qt::ControlModifier | Qt::ShiftModifier);
    auto item = [&](const char *action) {
      wait(action, [&] {
        auto *focus = window->activeFocusItem();
        return focus && focus->property("actionId").toString() == action;
      });
    };
    item("pasteMove");
    key(Qt::Key_Down);
    item("pasteCopy");
    key(Qt::Key_Down);
    item("pasteLink");
    key(Qt::Key_Return);
  } else {
    key(Qt::Key_V, Qt::ControlModifier);
  }
  wait("publication", [&] {
    return window->property("transferJobsIdle").toBool() &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           model->property("count").toInt() == 2 &&
           QFileInfo::exists("/work/home/payload.txt");
  });
  qInfo() << "keyboard paste published" << mode;
  qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(surface);
      if (!window || !window->isVisible())
        continue;
      auto *view = window->findChild<QQuickItem *>("folderView");
      auto *model = window->findChild<QObject *>("folderModel");
      if (view && model && view->hasActiveFocus() &&
          !model->property("busy").toBool() &&
          model->property("count").toInt() == 1) {
        timer->stop();
        paste(window, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
