// REQ-KBD-131 §8.2.3 fallback. Real key events, no direct action or model
// calls.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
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
  auto wait = [&](auto condition, const char *label, int timeout = 10000) {
    if (!QTest::qWaitFor(condition, timeout))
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
  const bool mixed = mode == "mixed-replace" || mode == "mixed-merge";
  const bool merge = mode == "merge" || mode == "mixed-merge";
  const bool all = mode == "replace-all" || mixed;
  const int count = mixed ? 2 : (all ? 100 : 1);
  const bool folderPair = mode == "merge" || mode == "replace-folder";
  const bool conflict = all || mode == "replace" || folderPair;
  const QString name = folderPair ? "bundle" : "a.txt";
  auto select = [&] {
    key(Qt::Key_Home);
    if (all) {
      ctrl(Qt::Key_A);
      wait([&] { return view->property("selectionCount").toInt() == count; },
           "all source rows selected");
      return;
    }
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
          if (all)
            return data && data->urls().size() == count;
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
          return ready() && folder->rowCount() == count &&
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
                   dialog->property("conflictsLeft").toInt() == count;
          },
          "collision");
      const auto target =
          merge ? QStringLiteral("Merge") : QStringLiteral("Replace");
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
      if (all || !seek(target)) {
        if (!seek("Compare"))
          fail("Comparison button was unreachable in the conflict dialog");
        key(Qt::Key_Space);
        wait(
            [&] {
              auto *decision =
                  window->findChild<QQuickItem *>("copyPairDecision");
              return dialog->property("comparing").toBool() && decision &&
                     decision->isVisible() &&
                     dialog->property("comparisonState").toString() !=
                         "inactive";
            },
            "comparison details and decision controls loaded");
        if (all) {
          auto *toggle = window->findChild<QQuickItem *>("copyApplyToAll");
          auto *hint = window->findChild<QQuickItem *>("copyConflictHint");
          auto *mergeButton = window->findChild<QQuickItem *>("copyMerge");
          if (!toggle || !hint || !mergeButton)
            fail("Missing scope controls");
          auto enableAll = [&] {
            if (!seek("Apply to all conflicts") ||
                window->activeFocusItem() != toggle)
              fail("Missing Apply to all conflicts");
            if (toggle->property("checked").toBool())
              fail("All-conflicts scope leaked across pairs");
            key(Qt::Key_Space);
            const auto text = hint->property("text").toString();
            if (!toggle->property("checked").toBool() || !hint->isVisible() ||
                !text.contains("file pairs") ||
                !text.contains("entire folder pairs") ||
                !text.contains("backup names") || !text.contains("no Undo"))
              fail("Missing all-conflicts replacement disclosure");
            if (mergeButton->isVisible() &&
                (!text.contains("Merge combines all folder pairs") ||
                 !text.contains("File conflicts, links in conflict and "
                                "mismatched types are skipped")))
              fail("Missing merge exclusions");
          };
          enableAll();
          if (mixed) {
            // Exercise the reset in both directions regardless of folder
            // sorting.
            auto changePair = [&](bool next) {
              const bool wasFolder = mergeButton->isVisible();
              if (!seek(next ? "Next" : "Previous"))
                fail("Missing comparison navigation");
              key(Qt::Key_Space);
              wait(
                  [&] {
                    return dialog->property("pairIndex").toInt() ==
                               (next ? 1 : 0) &&
                           toggle->isVisible() &&
                           mergeButton->isVisible() != wasFolder;
                  },
                  "other conflict type loaded");
              enableAll();
            };
            changePair(true);
            changePair(false);
            if (mergeButton->isVisible() != merge)
              changePair(true);
          }
        }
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
          "completed conflict action", all ? 75000 : 10000);
      auto *job = window->findChild<QObject *>("copyJob");
      const auto report =
          QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8())
              .object();
      const int skipped = mixed && merge ? 1 : 0;
      if (!job->property("canUndo").isValid() ||
          report.value("phase").toInt() != 3 ||
          report.value("copied").toInt() != count - skipped ||
          report.value("skipped").toInt(-1) != skipped ||
          report.value("errors").toInt(-1) != 0 ||
          report.value("failed").toInt(-1) != skipped ||
          job->property("canUndo").toBool() != merge) {
        fprintf(stderr, "copy phase=%d copied=%d failed=%d undo=%d error=%s\n",
                report.value("phase").toInt(), report.value("copied").toInt(),
                report.value("failed").toInt(),
                job->property("canUndo").toBool(),
                qPrintable(report.value("error").toString()));
        fail("Wrong conflict outcome or unsafe Undo offer");
      }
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
