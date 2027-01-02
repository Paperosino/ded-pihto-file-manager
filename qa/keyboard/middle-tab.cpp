// REQ-KBD-001/131. Exercise both branches through actual window shortcuts.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QImage>
#include <QJSValue>
#include <QMetaProperty>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    const auto mode = qEnvironmentVariable("TAB_CASE");
    const int index = QStringList{"list", "columns", "tree", "gallery"}.indexOf(mode);
    auto *view = w->findChild<QQuickItem *>("folderView");
    auto *dialog = w->findChild<QObject *>("quickView");
    const auto role = model->roleNames().key("entryUri", -1);
    const QString home = "/work/home";
    const auto folder = QUrl::fromLocalFile(home + "/a").toString();
    const auto file = QUrl::fromLocalFile(home + "/z.txt").toString();
    auto tabs = [&] {
        return w->property("tabLocations").value<QJSValue>().toVariant().toStringList();
    };
    auto active = [&] { return w->property("activeTab").toInt(); };
    auto returnTab = [&] { return w->property("previewReturnTab").toInt(); };
    auto cursor = [&]() -> QString {
        if (!view)
            return {};
        if (mode == "list")
            return model->index(view->property("currentIndex").toInt(), 0).data(role).toString();
        auto *pane = view->findChild<QQuickItem *>(mode == "tree" ? QString("treeViewport") : mode + "View");
        return pane && pane->isVisible() ? pane->property("currentUri").toString() : QString();
    };
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        fprintf(stderr, "FAIL %s %s cursor=%s tabs=%s active=%d return=%d location=%s focus=%s\n",
                qPrintable(mode), step, qPrintable(cursor()), qPrintable(tabs().join("|")),
                active(), returnTab(), qPrintable(model->property("location").toString()),
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto expect = [&](auto condition, const char *step) {
        check(QTest::qWaitFor(condition, 8000), step);
    };
    check(index >= 0 && view && dialog && role >= 0, "window controls");
    auto original = [&] {
        return model->property("location").toString() == home && model->rowCount() == 2 &&
               !model->property("busy").toBool() && !model->property("refreshing").toBool() &&
               !model->property("sorting").toBool();
    };
    auto *registry = w->findChild<QObject *>("actionRegistry");
    auto available = [&] {
        return registry && registry->property("middleTabReason").isValid() &&
               registry->property("middleTabReason").toString().isEmpty();
    };
    auto ready = [&] {
        return original() && view->hasActiveFocus() && !view->property("switching").toBool() &&
               active() == 0 && returnTab() == -1 && !dialog->property("visible").toBool();
    };
    expect([&] { return ready() && tabs() == QStringList{home}; }, "initial single tab");
    QTest::keyClick(w, Qt::Key(Qt::Key_2 + index), Qt::ControlModifier);
    expect([&] {
        return ready() && view->property("mode").toString() == mode && !cursor().isEmpty();
    }, "projection ready");
    QTest::keyClick(w, Qt::Key_Home);
    expect([&] { return ready() && available() && cursor() == folder; }, "folder cursor");
    const auto chord = Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier;
    const auto *meta = w->metaObject();
    QSignalSpy changes(w, meta->property(meta->indexOfProperty("activeTab")).notifySignal());
    check(changes.isValid(), "activeTab notifier");
    QTest::keyClick(w, Qt::Key_Return, chord);
    expect([&] { return ready() && cursor() == folder && tabs() == QStringList{home, folder}; },
           "background folder");
    check(changes.isEmpty() && w->grabWindow().save("/work/background.png"), "background focus");
    QTest::keyClick(w, Qt::Key_End);
    expect([&] { return ready() && available() && cursor() == file; }, "file cursor");
    check(changes.isEmpty(), "uninterrupted active tab");
    QTest::keyClick(w, Qt::Key_Enter, chord);
    expect([&] {
        auto *body = w->findChild<QQuickItem *>("quickViewText");
        return original() && active() == 2 && returnTab() == 0 &&
               tabs() == QStringList{home, folder, file} && dialog->property("opened").toBool() &&
               dialog->property("modal").toBool() && dialog->property("entryUri").toString() == file &&
               body && body->isVisible() && body->property("text").toString() == "preview in " + mode;
    }, "temporary preview content");
    check(w->grabWindow().save("/work/preview.png"), "preview frame");
    QTest::keyClick(w, Qt::Key_Escape);
    expect([&] {
        return ready() && tabs() == QStringList{home, folder} && cursor() == file &&
               view->property("mode").toString() == mode;
    }, "Escape restores original tab, cursor and focus");
    check(changes.count() == 2, "only enter and leave preview");
    fprintf(stderr, "PASS middle-tab %s\n", qPrintable(mode));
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
