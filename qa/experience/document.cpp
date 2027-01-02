#include "../choose-folder.hpp"
// REQ-KBD-131 §8.2. All interaction goes through the active window.
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSaveFile>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

[[noreturn]] static void fail(const char *step) {
  std::fprintf(stderr, "FAIL E10 %s\n", step);
  std::fflush(stderr);
  std::_Exit(91);
}

static QQuickItem *visible(QQuickItem *root, const char *name) {
  if (!root || !root->isVisible() || root->opacity() <= 0)
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *found = visible(child, name))
      return found;
  return nullptr;
}

static void exercise(QQuickWindow *window, QQuickItem *view) {
  QFile pipe;
  if (!pipe.open(stdin, QIODevice::ReadOnly))
    fail("fixture pipe");
  const auto tokens = pipe.readAll();
  if (tokens.size() != 64)
    fail("fixture input");
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(window, code, mods);
    QCoreApplication::processEvents();
  };
  auto item = [&](const char *name) {
    return visible(window->contentItem(), name);
  };
  auto focused = [&](const char *name) {
    auto *field = item(name);
    return field && field->isEnabled() && field->hasActiveFocus();
  };
  auto reach = [&](const char *name) {
    for (int n = 0; n < 100 && !focused(name); ++n)
      key(Qt::Key_Tab);
    if (!focused(name))
      fail(name);
    return item(name);
  };
  auto type = [&](const QByteArray &text) {
    key(Qt::Key_A, Qt::ControlModifier);
    for (char c : text)
      QTest::keyClick(window, c);
  };
  auto *places = window->findChild<QObject *>("placesModel");
  auto open = [&] {
    if (!QTest::qWaitFor(
            [&] {
              auto *list = item("placesList");
              return view->hasActiveFocus() && list &&
                     list->property("count").toInt() > 0 && places &&
                     places->property("ready").toBool() &&
                     !places->property("busy").toBool();
            },
            8000))
      fail("places");
    key(Qt::Key_F6);
    if (!QTest::qWaitFor([&] { return focused("placesList"); }))
      fail("places focus");
    key(Qt::Key_Tab);
    if (!QTest::qWaitFor([&] { return focused("storageButton"); }))
      fail("network focus");
    key(Qt::Key_Space);
    if (!QTest::qWaitFor(
            [&] {
              auto *address = item("serverAddress");
              auto *dialog = window->findChild<QObject *>("storageDialog");
              return dialog && dialog->property("opened").toBool() && address &&
                     address->isEnabled();
            },
            8000))
      fail("dialog");
    auto *address = reach("serverAddress");
    if (!address->property("text").toString().isEmpty())
      fail("stale address");
    const auto url = qgetenv("DAV_URL");
    type(url);
    if (address->property("text").toString().toLatin1() != url)
      fail("address");
    auto *user = reach("remoteUser");
    if (!user->property("text").toString().isEmpty())
      fail("stale account");
    type("reader");
    key(Qt::Key_Return);
    if (!focused("remoteSecret"))
      fail("username Return");
  };
  open();
  auto *model = window->findChild<QObject *>("storageModel");
  auto *dialog = window->findChild<QObject *>("storageDialog");
  if (!model || !dialog)
    fail("missing native model");
  auto busy = [&] { return model->property("busy").toBool(); };
  auto empty = [&] {
    return model->property("remote").toString().isEmpty() &&
           model->property("preliminary").toString().isEmpty() &&
           !model->property("waiting").toBool() && !item("remoteRowName");
  };
  auto close = [&] {
    key(Qt::Key_Escape);
    if (!QTest::qWaitFor([&] {
          return !dialog->property("visible").toBool() &&
                 view->hasActiveFocus() && !busy() && empty();
        }))
      fail("Escape or focus restoration");
    for (const char *name : {"remoteSecret", "remoteUser", "serverAddress"}) {
      auto *field = window->findChild<QQuickItem *>(name);
      if (!field || !field->property("text").toString().isEmpty())
        fail("retained field");
    }
  };
  auto submit = [&](bool correct) {
    if (!empty() || busy())
      fail("unexpected previous session");
    auto *field = reach("remoteSecret");
    if (!field->property("text").toString().isEmpty() ||
        field->property("echoMode").toInt() != 2)
      fail("unmasked or retained password");
    for (const char *name : {"anonymousAccess", "rememberPassword"}) {
      auto *control = item(name);
      if (!control || control->property("checked").toBool())
        fail("credential mode");
    }
    const auto token = tokens.mid(correct ? 32 : 0, 32);
    type(token);
    if (field->property("text").toString().toLatin1() != token)
      fail("credential input");
    key(Qt::Key_Return);
    if (!field->property("text").toString().isEmpty())
      fail("secret not cleared on submit");
  };
  auto state = [&] { return model->property("workStatus").toString(); };
  auto path = [&] { return model->property("workPath").toString(); };
  auto ready = [&] {
    return !busy() && !model->property("workChecking").toBool();
  };
  auto read = [](const QString &file) {
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
  };
  auto wait = [&](auto test, const char *why) {
    if (!QTest::qWaitFor(test, 8000)) {
      fprintf(stderr, "state=%s error=%s copy=%s\n", qPrintable(state()),
              qPrintable(model->property("failure").toString()),
              qPrintable(path()));
      window->grabWindow().save("/work/failure.png");
      fail(why);
    }
  };
  auto click = [&](const char *id) {
    wait([&] { return ready() && item(id) && item(id)->isEnabled(); }, id);
    auto *button = item(id);
    QTest::mouseClick(
        window, Qt::LeftButton, Qt::NoModifier,
        button->mapToScene(button->boundingRect().center()).toPoint());
  };
  auto capture = [&](const char *id) {
    if (!item("workingCopyPath") ||
        item("workingCopyPath")->property("text").toString() != path() ||
        !window->grabWindow().save(QString("/work/%1.png").arg(id)))
      fail("path or capture");
  };
  submit(true);
  wait([&] { return ready() && item("editDocument-0"); }, "DAV listing");
  auto *download = item("chooseDownloadFolder");
  if (!chooseFolder(window, download, "/work/storage", "downloadFolder", true))
    fail("download cancel");
  if (!chooseFolder(window, download, "/work/storage", "downloadFolder"))
    fail("download choice");
  if (dialog->property("localFolder").toString() != "file:///work/storage" ||
      !item("downloadDestination")->property("text").toString().contains("storage"))
    fail("download picker");
  for (int pass = 0; pass < 2; ++pass) {
    click("editDocument-0");
    wait(
        [&] {
          return ready() && state() == "clean" &&
                 read("/work/launches").count('\n') == 1 + pass * 2;
        },
        "handler");
    const auto local = path();
    if (read(local) != (pass ? "parallel" : "original") ||
        item("sendWorkingCopy"))
      fail("initial state");
    QWindow other;
    other.show();
    other.requestActivate();
    wait([&] { return other.isActive(); }, "focus leaves");
    QSaveFile f(local);
    if (!f.open(QIODevice::WriteOnly) || f.write("local edit") != 10 ||
        !f.commit())
      fail("atomic save");
    window->requestActivate();
    wait(
        [&] {
          return ready() && state() == "dirty" && item("sendWorkingCopy");
        },
        "return prompt");
    other.hide();
    capture("dirty");
    click("sendWorkingCopy");
    if (!pass) {
      wait(
          [&] {
            return ready() && !model->property("failure").toString().isEmpty();
          },
          "network failure");
      if (read(local) != "local edit" || state() != "dirty")
        fail("offline copy");
      if (item("workingConflictCard") || !item("storageError"))
        fail("connection failure mistaken for conflict");
      capture("offline");
      click("reopenWorkingCopy");
      wait([&] { return ready() && read("/work/launches").count('\n') == 2; },
           "reopen");
      if (path() != local || read(local) != "local edit")
        fail("reused copy");
      click("sendWorkingCopy");
      wait(
          [&] {
            return ready() && state() == "conflict" && !item("sendWorkingCopy");
          },
          "conflict");
      wait([&] { return item("workingConflictCard") && item("workingConflictDetails"); },
           "conflict card");
      if (item("storageError") || item("workingConflictReason") || read(local) != "local edit")
        fail("duplicate or prematurely expanded conflict");
      capture("conflict");
      click("workingConflictDetails");
      wait([&] {
        auto *reason = item("workingConflictReason");
        return reason && reason->property("text").toString().contains("HTTP 412");
      }, "server precondition detail");
      auto checkCard = [&] {
        auto *panel = item("workingConflictCard");
        if (!panel)
          fail("missing conflict surface");
        const auto bounds = panel->mapRectToScene(panel->boundingRect());
        if (!window->contentItem()->boundingRect().contains(bounds))
          fail("conflict surface outside window");
        auto *list = item("remoteList");
        auto *entry = item("remoteRowName");
        if (!list || !entry || !list->mapRectToScene(list->boundingRect())
                                    .contains(entry->mapRectToScene(entry->boundingRect())))
          fail("conflict obscures remote entry");
        for (auto *id : {"reopenWorkingCopy", "detachWorkingCopy", "workingCopyPath",
                         "workingCopyStatus", "workingConflictDetails", "workingConflictReason"}) {
          auto *control = item(id);
          if (!control || !bounds.contains(control->mapRectToScene(control->boundingRect())))
            fail(id);
        }
      };
      const auto originalSize = window->size();
      window->resize(580, 720);
      wait([&] { return dialog->property("width").toInt() < 580; }, "narrow dialog");
      window->grabWindow();
      checkCard();
      capture("conflict-narrow");
      window->resize(originalSize);
      wait([&] { return window->size() == originalSize; }, "regular window");
      window->grabWindow();
      checkCard();
      capture("conflict-details");
      close();
      open();
      if (path() != local || state() != "conflict" || !item("workingCopyPath"))
        fail("lost recovery path");
      if (!item("workingConflictCard") || item("workingConflictReason"))
        fail("reopened conflict should start collapsed");
      submit(true);
      wait([&] { return ready() && item("remoteRowName"); }, "fresh listing");
      if (item("sendWorkingCopy"))
        fail("stale upload");
      click("detachWorkingCopy");
      wait([&] { return path().isEmpty(); }, "detach");
      if (read(local) != "local edit")
        fail("detach deleted file");
    } else {
      wait(
          [&] {
            return ready() && state() == "sent" && !item("sendWorkingCopy");
          },
          "sent");
      capture("sent");
    }
  }
  close();
  fprintf(stderr, "PASS E10 local document handler and focus return\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *candidate : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(candidate);
      auto *view =
          window ? window->findChild<QQuickItem *>("folderView") : nullptr;
      if (!view || !view->hasActiveFocus())
        continue;
      timer->stop();
      exercise(window, view);
      return;
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
