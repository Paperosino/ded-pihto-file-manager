// REQ-KBD-131 §8.2.4 / REQ-ARCV-172. No clipboard injection or model calls.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static bool exercise(QQuickWindow *w, QQuickItem *view,
                     QAbstractItemModel *model) {
  const auto mode = qgetenv("CASE");
  const QString path = "/work/target/bundle.zip";
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto ready = [&](const QString &location, int rows) {
    return w->isActive() && view->hasActiveFocus() &&
           model->property("location").toString() == location &&
           model->rowCount() == rows &&
           model->property("error").toString().isEmpty() &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("sorting").toBool();
  };
  auto trace = [&](const char *label) {
    auto *notice = w->findChild<QQuickItem *>("volumeReadOnlyNotice");
    fprintf(
        stderr,
        "%s %s location=%s rows=%d focus=%s volumeReadOnly=%d notice=%d "
        "writableLocation=%d pasteEnabled=%d\n",
        mode.constData(), label,
        qPrintable(model->property("location").toString()), model->rowCount(),
        w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName())
                             : "-",
        model->property("volumeReadOnly").toBool(),
        notice && notice->isVisible(),
        view->property("writableLocation").toBool(),
        view->property("pasteEnabled").toBool());
  };
  auto wait = [&](auto predicate, const char *label) {
    if (!QTest::qWaitFor(predicate, 8000)) {
      trace(label);
      std::exit(1);
    }
  };
  if (mode != "add" && mode != "replace") {
    auto focus = [&] {
      return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                  : QString();
    };
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *dialog = w->findChild<QObject *>("tarDialog");
    wait([&] { return ready("/work/home", 2); }, "two local files");
    key(Qt::Key_A, Qt::ControlModifier);
    wait([&] { return view->property("selectionCount").toInt() == 2; },
         "source and archive");
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return focus() == "commandQuery"; }, "palette");
    for (char c : QByteArray("add file to existing archive"))
      QTest::keyClick(w, c);
    wait(
        [&] {
          return palette &&
                 palette->property("selectedCode").toString() == "addToArchive";
        },
        "explicit command");
    key(Qt::Key_Return);
    const QString title = mode == "tar" ? "Add change.bin to bundle.tar"
                                        : "Add change.bin to bundle.zip";
    wait(
        [&] {
          return dialog && dialog->property("opened").toBool() &&
                 focus() == "tarCancel" &&
                 dialog->property("adding").toBool() &&
                 !dialog->property("estimate").toString().isEmpty() &&
                 dialog->property("filename").toString() == title;
        },
        "confirmation and estimate");
    if (mode == "cancel") {
      key(Qt::Key_Escape);
    } else {
      for (int i = 0; i < 12 && focus() != "tarConfirm"; ++i)
        key(Qt::Key_Tab);
      if (focus() != "tarConfirm")
        return false;
      key(Qt::Key_Space);
    }
    wait(
        [&] {
          return ready("/work/home", 2) &&
                 !dialog->property("visible").toBool() &&
                 !dialog->property("running").toBool();
        },
        "operation finished");
    const auto notice = dialog->property("notice").toString();
    fprintf(stderr, "archive result %s\n", qPrintable(notice));
    if (mode == "cancel")
      return notice.isEmpty();
    if (mode == "duplicate")
      return notice == "A file with this name is already in the archive. "
                       "Nothing was replaced.";
    return notice == "File added to archive.";
  }
  auto copied = [] {
    auto *mime = QGuiApplication::clipboard()->mimeData();
    return mime &&
           mime->urls() ==
               QList<QUrl>{QUrl::fromLocalFile("/work/home/change.bin")};
  };
  wait([&] { return ready("/work/home", 1); }, "source");
  key(Qt::Key_Home);
  key(Qt::Key_A, Qt::ControlModifier);
  key(Qt::Key_C, Qt::ControlModifier);
  wait(copied, "Ctrl+C source URL");
  key(Qt::Key_L, Qt::ControlModifier);
  for (char c : QByteArray("/work/target"))
    QTest::keyClick(w, c);
  key(Qt::Key_Return);
  wait([&] { return ready("/work/target", 1) && copied(); },
       "target directory");
  key(Qt::Key_Home);
  key(Qt::Key_Return);
  const auto root = "archive://" + path + "!/";
  wait([&] { return ready(root, mode == "add" ? 1 : 2) && copied(); },
       "Enter ZIP");
  auto protectedView = [&] {
    auto *notice = w->findChild<QQuickItem *>("volumeReadOnlyNotice");
    const auto writable = view->property("writableLocation");
    const auto paste = view->property("pasteEnabled");
    return ready(root, mode == "add" ? 1 : 2) && copied() &&
           model->property("volumeReadOnly").toBool() && notice &&
           notice->isVisible() && writable.isValid() && !writable.toBool() &&
           paste.isValid() && !paste.toBool() &&
           !w->property("anyModalOpen").toBool();
  };
  trace("before Ctrl+V");
  if (!protectedView())
    return false;
  key(Qt::Key_V, Qt::ControlModifier);
  trace("after Ctrl+V");
  if (!protectedView())
    return false;
  key(Qt::Key_Backspace);
  wait([&] { return ready("/work/target", 1) && copied(); }, "return from ZIP");
  return true;
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (!view || !model || !view->hasActiveFocus())
        continue;
      timer->stop();
      if (!exercise(w, view, model))
        std::exit(1);
      fprintf(stderr, "PASS archive route %s\n", qgetenv("CASE").constData());
      qApp->quit();
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
