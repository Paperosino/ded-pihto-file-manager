// REQ-UX-003, criterion 16. Stall only the first real walk inside the guest.
#include "../cancel-routes/progress_frame.h"
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstring>
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <functional>
#include <poll.h>
#include <unistd.h>

static bool indexWorker() {
  char args[256]{};
  const int fd = open("/proc/self/cmdline", O_RDONLY | O_CLOEXEC);
  if (fd < 0)
    return false;
  const auto count = read(fd, args, sizeof(args) - 1);
  close(fd);
  const auto next = strlen(args) + 1;
  return count > 0 && next < size_t(count) &&
         !strcmp(args + next, "--hics-index-worker");
}

extern "C" DIR *opendir(const char *path) {
  static const auto real =
      reinterpret_cast<decltype(&opendir)>(dlsym(RTLD_NEXT, "opendir"));
  if (!strcmp(path, "/work/home/gated") && !access("/work/armed", F_OK) &&
      indexWorker()) {
    if (!access("/work/late-armed", F_OK)) {
      const int late = open("/work/late-worker",
                            O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
      if (late >= 0) {
        dprintf(late, "%d", int(getpid()));
        close(late);
      }
    }
    const int fd =
        open("/work/worker", O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    if (fd >= 0) {
      dprintf(fd, "%d", int(getpid()));
      close(fd);
      // The parent closes the private request pipe on cancellation. Do
      // not consume bytes or inject directory entries or search results.
      pollfd pipe{STDIN_FILENO, 0, 0};
      if (poll(&pipe, 1, 15000) != 1 || !(pipe.revents & POLLHUP))
        _exit(80);
      const int done =
          open("/work/eof", O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
      if (done >= 0)
        close(done);
    }
  }
  return real(path);
}

// Let Qt deliver a real queued reply only after the replacement has published.
// Never swallow, duplicate or manufacture a MetaCall.
class LateReply final : public QObject {
public:
  std::function<void()> replace;
  bool entered = false;
  bool eventFilter(QObject *receiver, QEvent *event) override {
    if (!entered && event->type() == QEvent::MetaCall &&
        receiver->property("busy").toBool()) {
      entered = true;
      replace();
    }
    return false;
  }
};

static void run(QQuickWindow *w) {
  static ProgressFrame frame;
  auto item = [w](const char *name) {
    return w->findChild<QQuickItem *>(name);
  };
  auto *model = w->findChild<QObject *>("indexedSearch");
  auto *popup = w->findChild<QObject *>("searchDialog");
  auto *view = item("folderView"), *field = item("searchQuery"),
       *hits = item("searchResults");
  auto *stop = item("closeSearchDialog"), *early = item("searchPendingStatus"),
       *activity = item("searchActivity");
  if (!view || !model || !popup || !field || !hits || !stop || !early ||
      !activity)
    qFatal("missing search controls");
  auto busy = [&] { return model->property("busy").toBool(); };
  auto snapshot = [&] { return model->property("snapshot").toByteArray(); };
  auto wait = [&](auto condition, const char *why) {
    if (QTest::qWaitFor(condition, 8000))
      return;
    qCritical() << "FAIL search-cancel" << why << busy()
                << field->property("text") << w->activeFocusItem()
                << snapshot().left(500);
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, k, mods);
  };
  auto click = [&](QQuickItem *control) {
    if (!control || !control->isEnabled() || !control->isVisible())
      qFatal("unavailable control");
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        control->mapToScene(control->boundingRect().center()).toPoint());
  };
  auto openSearch = [&] {
    wait(
        [&] {
          return view->hasActiveFocus() && !popup->property("visible").toBool();
        },
        "folder focus");
    key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
    wait(
        [&] {
          return popup->property("opened").toBool() && field->hasActiveFocus();
        },
        "open");
    click(item("searchWalk"));
    click(field);
    wait(
        [&] {
          return field->hasActiveFocus() && popup->property("walk").toBool();
        },
        "without index");
  };
  auto type = [&](const QByteArray &text) {
    key(Qt::Key_A, Qt::ControlModifier);
    for (char c : text)
      QTest::keyClick(w, c);
    if (field->property("text").toByteArray() != text || busy())
      qFatal("query not staged before Enter");
  };
  auto result = [&](const QString &name) {
    const auto report = QJsonDocument::fromJson(snapshot()).object();
    const auto rows = report.value("rows").toArray();
    const auto expected = "file:///work/home/gated/" + name + ".txt";
    QQuickItem *hit = nullptr;
    if (hits->property("count").toInt() != 1 ||
        !QMetaObject::invokeMethod(hits, "itemAtIndex",
                                   Q_RETURN_ARG(QQuickItem *, hit),
                                   Q_ARG(int, 0)) ||
        !hit || !hit->isVisible())
      return false;
    QVariant data = hit->property("modelData");
    if (data.metaType() == QMetaType::fromType<QJSValue>())
      data = data.value<QJSValue>().toVariant();
    return !busy() && popup->property("opened").toBool() &&
           field->property("text").toString() == name &&
           report.value("indexed") == QJsonValue(false) &&
           !report.value("scanIncomplete").toBool() &&
           report.value("totalRows").toInt() == 1 && rows.size() == 1 &&
           rows.first().toObject().value("uri").toString() == expected &&
           data.toMap().value("uri").toString() == expected &&
           !early->isVisible() && !activity->isVisible();
  };
  const auto mode = qgetenv("MODE");
  openSearch();
  type("oldhit");
  QFile armed("/work/armed");
  if (!armed.open(QIODevice::NewOnly | QIODevice::WriteOnly))
    qFatal("arm");
  armed.close();
  const QString label = QStringLiteral("Searching folders…");
  auto available = [=](const char *id) -> QQuickItem * {
    if (!model->property("busy").toBool() ||
        stop->property("text").toString() != "Cancel")
      return nullptr;
    return item(id);
  };
  frame.start(w, available, "searchPendingStatus", "closeSearchDialog", label);
  key(Qt::Key_Return);
  wait([&] { return frame.swapped.load() > 0; }, "first progress frame");
  if (!early->isVisible() || !busy() || activity->isVisible() ||
      stop->property("compact").toBool())
    qFatal("missing early text or cancel label");
  auto capture = [&](QQuickItem *status, const QString &name) {
    const auto image = w->grabWindow();
    if (image.size() != w->size() || !image.save("/work/" + name + ".png"))
      qFatal("frame capture");
    for (auto *control : {status, stop}) {
      const auto rect =
          control->mapRectToScene(control->boundingRect()).toAlignedRect();
      if (rect.isEmpty() || !image.rect().contains(rect) ||
          !image.copy(rect).save("/work/" + name + "-" + control->objectName() +
                                 ".png"))
        qFatal("control bounds");
    }
  };
  capture(early, "early");
  QByteArray pid;
  wait(
      [&] {
        QFile worker("/work/worker");
        if (!worker.open(QIODevice::ReadOnly))
          return false;
        pid = worker.readAll();
        QFile args("/proc/" + pid + "/cmdline");
        return pid.toInt() > 0 && args.open(QIODevice::ReadOnly) &&
               args.readAll().split('\0').contains("--hics-index-worker");
      },
      "real index worker inside opendir");
  QElapsedTimer held;
  held.start();
  wait(
      [&] {
        return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline() &&
               activity->isVisible() &&
               activity->property("text").toString() == label;
      },
      "held request");
  if (!busy() || !snapshot().isEmpty() || !stop->isEnabled() ||
      !stop->isVisible() || stop->property("text").toString() != "Cancel" ||
      QFile::exists("/work/eof"))
    qFatal("operation not held");
  capture(activity, "held");
  fprintf(stderr, "HELD search %s pid=%s held_ns=%lld\n", mode.constData(),
          pid.constData(), static_cast<long long>(held.nsecsElapsed()));
  frame.report("search", mode.constData());
  if (mode == "escape")
    key(Qt::Key_Escape);
  else if (mode == "button")
    click(stop);
  else
    qFatal("unknown mode");
  wait(
      [&] {
        return !busy() && snapshot().isEmpty() &&
               !popup->property("visible").toBool() && view->hasActiveFocus() &&
               QFile::exists("/work/eof") && !QFile::exists("/proc/" + pid);
      },
      "cancel, pipe EOF, worker reaped and focus restored");
  fprintf(stderr, "CANCEL search %s eof reaped cleared\n", mode.constData());
  openSearch();
  type("oldhit");
  key(Qt::Key_Return);
  wait([&] { return result("oldhit"); }, "same request retry");
  fprintf(stderr, "RETRY search %s oldhit.txt\n", mode.constData());
  type("oldhit");
  LateReply gate;
  const auto property = model->metaObject()->property(
      model->metaObject()->indexOfProperty("snapshot"));
  QSignalSpy changes(model, property.notifySignal());
  if (!changes.isValid() || !snapshot().isEmpty())
    qFatal("snapshot baseline");
  QFile late("/work/late-armed");
  if (!late.open(QIODevice::NewOnly | QIODevice::WriteOnly))
    qFatal("arm late worker");
  late.close();
  gate.replace = [&] {
    // Refuse to count an unrelated queued event from before the old scan.
    QFile oldWorker("/work/late-worker");
    if (!oldWorker.open(QIODevice::ReadOnly))
      qFatal("no old scan before queued reply");
    const auto oldPid = oldWorker.readAll();
    if (oldPid.toInt() <= 0 || oldPid == pid)
      qFatal("missing separate old scan");
    wait([&] { return !QFile::exists("/proc/" + oldPid); },
         "old worker finished before replacement");
    if (!busy() || !snapshot().isEmpty() || changes.count())
      qFatal("not holding the pending delivery");
    type("freshhit");
    key(Qt::Key_Return);
    wait([&] { return result("freshhit"); }, "new query before old callback");
  };
  model->installEventFilter(&gate);
  key(Qt::Key_Return);
  wait([&] { return gate.entered; }, "queued search callback");
  model->removeEventFilter(&gate);
  QCoreApplication::sendPostedEvents(model, QEvent::MetaCall);
  if (changes.count() != 1 || !result("freshhit"))
    qFatal("stale publication");
  fprintf(stderr, "REPLACE search %s freshhit.txt publications=%d\n",
          mode.constData(), int(changes.count()));
  fprintf(stderr, "PASS search-cancel %s worker-eof retry stale-reply\n",
          mode.constData());
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() || !w->findChild<QObject *>("indexedSearch"))
        continue;
      timer->stop();
      run(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
