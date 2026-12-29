// REQ-KBD-131 §8.2.3 fallback. Real key events, no direct action or model
// calls.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static void run(QQuickWindow *window, QQuickItem *view,
                QAbstractItemModel *folder) {
  const QByteArray mode = qgetenv("CASE");
  const QByteArray stage = qgetenv("STAGE");
  auto *journal = window->findChild<QObject *>("batchRenameModel");
  auto focus = [&] {
    auto *item = window->activeFocusItem();
    return item ? item->objectName() : QString();
  };
  auto fail = [&](const char *label) {
    auto state = [&](const char *name) {
      return journal && journal->property(name).isValid()
                 ? journal->property(name).toInt()
                 : -1;
    };
    fprintf(
        stderr,
        "FAIL keyboard %s/%s %s focus=%s path=%s rows=%d viewFocus=%d busy=%d "
        "refreshing=%d editing=%d journalBusy=%d undo=%d move=%d trash=%d "
        "create=%d\n",
        mode.constData(), stage.constData(), label, qPrintable(focus()),
        qPrintable(folder->property("location").toString()), folder->rowCount(),
        view->hasActiveFocus(), folder->property("busy").toBool(),
        folder->property("refreshing").toBool(),
        view->property("newFolderEditing").toBool(), state("busy"),
        state("canUndo"), state("moveUndo"), state("trashUndo"),
        state("createUndo"));
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  if (!journal || !journal->property("canUndo").isValid())
    fail("Missing batchRenameModel.canUndo");
  auto wait = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 10000))
      fail(label);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(window, k, m);
  };
  auto ctrl = [&](Qt::Key k) { key(k, Qt::ControlModifier); };
  auto type = [&](const QByteArray &text) {
    for (char c : text)
      QTest::keyClick(window, c);
  };
  auto ready = [&] {
    return view->hasActiveFocus() && !folder->property("busy").toBool() &&
           !folder->property("refreshing").toBool() &&
           !journal->property("busy").toBool() &&
           !view->property("newFolderEditing").toBool();
  };
  // Journal::last_move classifies a checked single rename as UndoKind::Move.
  auto offered = [&] {
    return journal->property("canUndo").toBool() &&
           journal->property("trashUndo").toBool() == (mode == "trash") &&
           journal->property("moveUndo").toBool() ==
               (mode == "move" || mode == "rename" || mode == "trash") &&
           journal->property("createUndo").toBool() == (mode == "create");
  };
  const bool conflict = mode == "replace" || mode == "merge";
  const QString name = mode == "merge" ? "bundle" : "a.txt";
  auto select = [&] {
    key(Qt::Key_Home);
    wait(
        [&] {
          const auto role = folder->roleNames().key("entryUri", -1);
          const int row = view->property("currentIndex").toInt();
          return role >= 0 && row >= 0 &&
                 view->property("selectionCount").toInt() == 1 &&
                 folder->index(row, 0).data(role).toString() ==
                     "file:///work/home/" + name;
        },
        "source cursor");
  };
  auto transfer = [&] {
    ctrl(conflict ? Qt::Key_C : Qt::Key_X);
    wait(
        [&] {
          auto *data = QGuiApplication::clipboard()->mimeData();
          return data &&
                 data->urls() ==
                     QList<QUrl>{QUrl::fromLocalFile("/work/home/" + name)};
        },
        "clipboard URI");
    ctrl(Qt::Key_L);
    wait([&] { return focus() == "addressField"; }, "address");
    type("/work/dest");
    key(Qt::Key_Return);
    wait(
        [&] {
          return ready() &&
                 folder->property("location").toString() == "/work/dest" &&
                 view->property("pasteEnabled").toBool();
        },
        "destination");
    ctrl(Qt::Key_V);
  };
  wait(ready, "initial keyboard focus");
  if (stage == "undo") {
    wait([&] { return ready() && offered(); }, "restored journal offer");
    ctrl(Qt::Key_Z);
    wait(
        [&] {
          return ready() && !journal->property("canUndo").toBool() &&
                 QFile::exists("/work/home/a.txt");
        },
        "Ctrl+Z consumed the restored operation");
  } else if (stage == "apply") {
    wait(
        [&] {
          return ready() && folder->rowCount() == 1 &&
                 !journal->property("canUndo").toBool();
        },
        "fresh profile");
    if (mode != "create")
      select();
    if (mode == "move" || conflict) {
      transfer();
    } else if (mode == "trash") {
      key(Qt::Key_Delete);
    } else if (mode == "rename" || mode == "create") {
      if (mode == "rename")
        key(Qt::Key_F2);
      else
        key(Qt::Key_M, Qt::ControlModifier | Qt::ShiftModifier);
      wait([&] { return focus() == "newFolderName"; }, "inline editor");
      ctrl(Qt::Key_A);
      type("result.txt");
      key(Qt::Key_Return);
    } else {
      fail("Unexpected mode");
    }
    if (conflict) {
      auto *dialog = window->findChild<QObject *>("copyDialog");
      wait(
          [&] {
            return dialog && dialog->property("opened").toBool() &&
                   dialog->property("conflictsLeft").toInt() == 1;
          },
          "collision");
      const auto target = mode == "replace" ? QStringLiteral("Replace")
                                            : QStringLiteral("Merge");
      auto seek = [&](const QString &label) {
        for (int i = 0; i < 40; ++i) {
          auto *item = window->activeFocusItem();
          if (!dialog->property("opened").toBool())
            fail("Focus left the conflict dialog");
          if (item && item->isVisible() && item->isEnabled()) {
            const QString text = item->property("text").toString();
            if (item->property("symbol").isValid())
              fprintf(stderr, "focus %s %s\n", qPrintable(focus()),
                      qPrintable(text));
            if (item->property("symbol").isValid() && text == label)
              return true;
          }
          key(Qt::Key_Tab);
        }
        return false;
      };
      if (!seek(target)) {
        if (!seek("Compare"))
          fail("Comparison button was unreachable in the conflict dialog");
        key(Qt::Key_Space);
        wait(
            [&] {
              auto *decision =
                  window->findChild<QQuickItem *>("copyPairDecision");
              return dialog->property("comparing").toBool() && decision &&
                     decision->isVisible();
            },
            "comparison details and decision controls loaded");
        if (!seek(target)) {
          fprintf(
              stderr,
              "BLOCKED keyboard conflict: %s not found in focus traversal\n",
              qPrintable(target));
          // The application launcher translates nonzero Qt exit codes into 1.
          std::fflush(stderr);
          std::_Exit(77);
        }
      }
      key(Qt::Key_Space);
      wait(
          [&] {
            auto *job = window->findChild<QObject *>("copyJob");
            return job && job->property("hasReport").toBool() &&
                   !job->property("busy").toBool();
          },
          "completed conflict action");
    } else {
      wait(ready, "view settled after mutation");
      wait(offered, "committed journal offer");
    }
  } else {
    fail("Unexpected stage");
  }
  fprintf(stderr, "PASS keyboard stage %s %s\n", mode.constData(),
          stage.constData());
  qApp->quit();
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(surface);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        run(w, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
