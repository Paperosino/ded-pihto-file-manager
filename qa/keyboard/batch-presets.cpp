// REQ-KBD-001. All changes originate in window key events.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QGuiApplication>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <sys/stat.h>

static bool displayed(QQuickItem *item, QQuickItem *viewport, const QString &before,
                      const QString &after) {
    if (!item->isVisible() || item->opacity() <= 0)
        return false;
    const auto text = item->property("text").toString();
    if (text.contains(before) && text.contains(after) &&
        viewport->boundingRect().intersects(item->mapRectToItem(viewport, item->boundingRect())))
        return true;
    for (auto *child : item->childItems())
        if (displayed(child, viewport, before, after))
            return true;
    return false;
}

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto item = [&](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto *view = item("folderView");
    auto *batch = w->findChild<QObject *>("batchRenameModel");
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        auto *focus = w->activeFocusItem();
        fprintf(stderr, "FAIL batch-presets %s focus=%s text=%s preview=%s\n", step,
                focus ? qPrintable(focus->objectName()) : "-",
                focus ? qPrintable(focus->property("text").toString()) : "-",
                batch ? qPrintable(batch->property("previewJson").toString()) : "-");
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto wait = [&](auto condition, const char *step) {
        check(QTest::qWaitFor(condition, 8000), step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto tabTo = [&](QQuickItem *target, const char *name, bool back = false) {
        check(target && target->isVisible() && target->isEnabled(), name);
        for (int i = 0; i < 32 && !target->hasActiveFocus(); ++i)
            key(back ? Qt::Key_Backtab : Qt::Key_Tab, back ? Qt::ShiftModifier : Qt::NoModifier);
        check(target->hasActiveFocus(), name);
        return target;
    };
    auto reach = [&](const char *name, bool back = false) {
        return tabTo(item(name), name, back);
    };
    check(view && batch, "controls");
    struct stat a {}, b {};
    check(::stat("/work/home/a.txt", &a) == 0 && ::stat("/work/home/b.txt", &b) == 0 &&
          a.st_ino != b.st_ino, "sources");
    auto same = [](const QString &name, const struct stat &source) {
        struct stat now {};
        return ::lstat(qPrintable("/work/home/" + name), &now) == 0 && S_ISREG(now.st_mode) &&
               now.st_dev == source.st_dev && now.st_ino == source.st_ino;
    };
    auto idle = [&] { return !batch->property("busy").toBool(); };
    wait([&] {
        return view->hasActiveFocus() && model->rowCount() == 2 && !model->property("busy").toBool()
               && !model->property("sorting").toBool() && idle() && !batch->property("canUndo").toBool();
    }, "initial view");
    // Numbering follows the visible order. Equal mtimes do not establish it.
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = item("commandQuery");
    check(palette && query, "palette controls");
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return query->hasActiveFocus(); }, "palette focus");
    for (char c : QByteArray("name"))
        QTest::keyClick(w, c);
    wait([&] { return palette->property("selectedCode").toString() == "sortName"; }, "sort name");
    key(Qt::Key_Return);
    const int nameRole = model->roleNames().key("name", -1);
    check(nameRole >= 0, "name role");
    auto rowName = [&](int row) {
        return model->index(row, 0).data(nameRole).toString().remove(QChar(0x2068)).remove(QChar(0x2069));
    };
    wait([&] {
        return view->hasActiveFocus() && model->property("sortField").toInt() == 0
               && !model->property("refreshing").toBool() && !model->property("sorting").toBool()
               && rowName(0) == "a.txt"
               && rowName(1) == "b.txt";
    }, "row order before selection");
    key(Qt::Key_A, Qt::ControlModifier);
    wait([&] { return view->property("selectionCount").toInt() == 2; }, "two selected files");
    key(Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
    auto *dialog = w->findChild<QObject *>("batchRenameDialog");
    check(dialog, "batch dialog created by shortcut");
    wait([&] {
        auto *pattern = item("batchRenamePattern");
        auto *presets = item("batchRenamePresets");
        return dialog->property("opened").toBool() && pattern && pattern->hasActiveFocus() &&
               presets && presets->property("count").toInt() == 2 && idle();
    }, "preset list");
    auto *picker = reach("batchRenamePresets", true);
    auto *preview = item("batchRenamePreview");
    auto *apply = item("batchRenameApply");
    check(preview && apply && picker->property("currentIndex").toInt() != 1, "initial preset");
    key(Qt::Key_Space);
    key(Qt::Key_Home);
    wait([&] { return picker->property("highlightedIndex").toInt() == 0; }, "first preset");
    key(Qt::Key_Down);
    wait([&] { return picker->property("highlightedIndex").toInt() == 1; }, "highlight Sequence");
    key(Qt::Key_Return);
    auto plan = [&](const QString &first, const QString &second, const char *step) {
        wait([&] {
            if (!idle() || !apply->isEnabled() || !batch->property("canApply").toBool() ||
                batch->property("canUndo").toBool() || preview->property("count").toInt() != 2)
                return false;
            const auto rows = QJsonDocument::fromJson(batch->property("previewJson").toString().toUtf8())
                                  .object().value("rows").toArray();
            if (rows.size() != 2)
                return false;
            for (int i = 0; i < 2; ++i) {
                const auto row = rows.at(i).toObject();
                const QString before = i ? "b.txt" : "a.txt";
                const auto &after = i ? second : first;
                if (row.value("old").toString() != before || row.value("new").toString() != after ||
                    !displayed(preview, preview, before, after))
                    return false;
            }
            return true;
        }, step);
        check(same("a.txt", a) && same("b.txt", b), "preview changed sources");
        fprintf(stderr, "CHECK %s a=%s b=%s\n", step, qPrintable(first), qPrintable(second));
    };
    plan("4.txt", "6.txt", "preset");
    check(picker->property("currentText").toString() == "Sequence" &&
          item("batchRenameMode") && item("batchRenameMode")->property("currentIndex").toInt() == 2,
          "loaded numbering preset");
    auto increase = [&](const char *name, int initial) {
        auto *counter = reach(name);
        check(counter->property("value").toInt() == initial, name);
        key(Qt::Key_Up);
        wait([&] { return counter->property("value").toInt() == initial + 1; }, name);
    };
    increase("batchRenameStart", 4);
    plan("5.txt", "7.txt", "start");
    if (qgetenv("PRESET_CASE") == "manage") {
        auto *name = reach("batchRenamePresetName", true);
        for (char c : QByteArray("edited"))
            QTest::keyClick(w, c);
        key(Qt::Key_A, Qt::ControlModifier);
        key(Qt::Key_X, Qt::ControlModifier);
        wait([&] {
            auto *save = item("batchRenameSavePreset");
            return name->hasActiveFocus() && name->property("text").toString().isEmpty()
                   && QGuiApplication::clipboard()->text() == "edited" && save && !save->isEnabled();
        }, "cut disables saving an empty preset name");
        key(Qt::Key_V, Qt::ControlModifier);
        wait([&] {
            return name->hasActiveFocus() && name->property("text").toString() == "edited"
                   && !name->property("pasteBusy").toBool() && item("batchRenameSavePreset")->isEnabled();
        }, "paste restores preset name");
        reach("batchRenameSavePreset");
        key(Qt::Key_Space);
        wait([&] { return picker->property("count").toInt() == 3; }, "saved third preset");
        reach("batchRenamePresets", true);
        key(Qt::Key_Space);
        key(Qt::Key_Home);
        key(Qt::Key_Down);
        wait([&] { return picker->property("highlightedIndex").toInt() == 1; }, "select original");
        key(Qt::Key_Return);
        plan("4.txt", "6.txt", "original preset still available");
        QQuickItem *remove = nullptr;
        for (auto *control : w->findChildren<QQuickItem *>()) {
            if (control->isVisible() && control->activeFocusOnTab()
                && control->property("text").toString() == "Delete preset") {
                check(!remove, "ambiguous delete preset");
                remove = control;
            }
        }
        tabTo(remove, "Delete preset");
        check(picker->property("currentText").toString() == "Sequence", "delete original only");
        key(Qt::Key_Space);
        wait([&] { return picker->property("count").toInt() == 2; }, "removed original");
        reach("batchRenamePresets", true);
        key(Qt::Key_Space);
        key(Qt::Key_End);
        wait([&] { return picker->property("highlightedIndex").toInt() == 1; }, "select saved preset");
        key(Qt::Key_Return);
        wait([&] { return picker->property("currentText").toString() == "edited"; }, "edited preset");
        plan("5.txt", "7.txt", "saved numbering survived deletion");
        key(Qt::Key_Escape);
        wait([&] {
            return !dialog->property("visible").toBool() && view->hasActiveFocus() &&
                   same("a.txt", a) && same("b.txt", b);
        }, "cancel without renaming");
        fprintf(stderr, "PASS batch-presets manage cut paste save delete reload focus\n");
        qApp->quit();
        return;
    }
    increase("batchRenameStep", 2);
    plan("5.txt", "8.txt", "step");
    increase("batchRenamePadding", 1);
    plan("05.txt", "08.txt", "padding");
    // Padding can give its text child the next Tab. Identify the checkbox
    // independently of the number of intermediate focus stops.
    QQuickItem *reverse = nullptr;
    for (auto *control : w->findChildren<QQuickItem *>()) {
        if (control->isVisible() && control->property("checked").isValid() &&
            control->property("text").toString() == "Reverse numbering") {
            check(!reverse, "ambiguous reverse toggle");
            reverse = control;
        }
    }
    tabTo(reverse, "Reverse numbering");
    check(w->activeFocusItem() == reverse && !reverse->property("checked").toBool(), "toggle");
    key(Qt::Key_Space);
    plan("08.txt", "05.txt", "reverse");
    check(reverse->property("checked").toBool() && w->grabWindow().save("/work/reverse.png"),
          "reverse frame");
    reach("batchRenameApply");
    key(Qt::Key_Space);
    wait([&] {
        return idle() && batch->property("canUndo").toBool() &&
               same("08.txt", a) && same("05.txt", b);
    }, "applied inode mapping");
    fprintf(stderr, "PASS batch-presets applied\n");
    qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
