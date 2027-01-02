// REQ-KBD-131: inspect the real Columns footer, including its clipped text.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QImage>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

// ListView owns its footer visually, not necessarily through the QObject tree.
static QQuickItem *visual(QQuickItem *root, const QString &name) {
    if (!root || root->objectName() == name)
        return root;
    for (auto *child : root->childItems())
        if (auto *found = visual(child, name))
            return found;
    return nullptr;
}

static bool visibleText(QQuickItem *text) {
    if (!text || !text->isVisible() || !text->window())
        return false;
    auto bounds = text->mapRectToScene(text->boundingRect());
    for (auto *p = text; p; p = p->parentItem()) {
        if (p->opacity() < 1)
            return false;
        if (p->clip())
            bounds &= p->mapRectToScene(p->boundingRect());
    }
    bounds &= text->window()->contentItem()->boundingRect();
    return !bounds.isEmpty() && text->property("contentWidth").toReal() > 0 &&
           text->property("contentHeight").toReal() > 0 &&
           bounds.width() >= text->property("contentWidth").toReal() &&
           bounds.height() >= text->property("contentHeight").toReal();
}

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto item = [&](const char *name) { return visual(w->contentItem(), name); };
    auto columns = [&] { return item("columnsView"); };
    auto body = [&] { return visual(item("columnsPreviewPanel"), "columnsPreviewText"); };
    auto prop = [](QObject *o, const char *name) { return o ? o->property(name) : QVariant(); };
    auto *dialog = w->findChild<QObject *>("quickView");
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        fprintf(stderr, "FAIL %s focus=%s cursor=%s preview=%s enabled=%d text=%s status=%s\n",
                step, qPrintable(prop(w->activeFocusItem(), "objectName").toString()),
                qPrintable(prop(columns(), "currentUri").toString()),
                qPrintable(prop(columns(), "previewUri").toString()),
                prop(columns(), "previewEnabled").toBool(),
                qPrintable(prop(body(), "text").toString()),
                qPrintable(prop(item("columnsPreviewStatus"), "text").toString()));
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto expect = [&](auto predicate, const char *step) {
        check(QTest::qWaitFor(predicate, 8000), step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    expect([&] {
        auto *view = item("folderView");
        return dialog && view && view->hasActiveFocus() && model->rowCount() == 2 &&
               !model->property("busy").toBool() && !model->property("sorting").toBool();
    }, "initial view");
    key(Qt::Key_3, Qt::ControlModifier);
    expect([&] {
        const auto value = prop(columns(), "activeDirectoryModel");
        auto *active = value.value<QObject *>();
        if (!active)
            active = value.value<QJSValue>().toQObject();
        return active && prop(active, "count").toInt() == 2 && !prop(active, "busy").toBool() &&
               prop(item("folderView"), "activeFocus").toBool();
    }, "Ctrl+3 opens Columns");

    auto preview = [&](const QString &file, const QString &text, const char *step) {
        const auto path = "/work/home/" + file;
        expect([&] {
            auto *pane = columns();
            auto *label = body();
            return pane && prop(pane, "previewEnabled").toBool() &&
                   prop(pane, "currentUri").toUrl().toLocalFile() == path &&
                   prop(pane, "previewUri").toUrl().toLocalFile() == path &&
                   prop(pane, "previewName").toString() == file &&
                   !prop(pane, "previewSnapshot").toString().isEmpty() &&
                   prop(pane, "renderedPreviewSnapshot") == prop(pane, "previewSnapshot") &&
                   !dialog->property("visible").toBool() && visibleText(label) &&
                   prop(label, "text").toString() == text;
        }, step);
    };
    key(Qt::Key_Home);
    preview("a.txt", "First panel: cedar", "Home first body");
    check(w->grabWindow().save("/work/first.png"), "first frame");
    key(Qt::Key_Down);
    preview("b.txt", "Second panel: maple", "Down replaces body");
    check(w->grabWindow().save("/work/second.png"), "second frame");
    key(Qt::Key_Up);
    preview("a.txt", "First panel: cedar", "Up restores first body");

    auto focus = [&](const char *name, const char *step) {
        for (int i = 0; i < 100 && w->activeFocusItem() != item(name); ++i)
            key(Qt::Key_Tab);
        check(item(name) && w->activeFocusItem() == item(name), step);
    };
    focus("columnsPreviewToggle", "Tab to preview toggle");
    key(Qt::Key_Space);
    expect([&] {
        auto *panel = item("columnsPreviewPanel");
        return panel && !panel->isVisible() && panel->width() == 0 &&
               !prop(columns(), "previewEnabled").toBool() &&
               prop(columns(), "renderedPreviewSnapshot").toString().isEmpty() &&
               prop(columns(), "currentUri").toUrl().toLocalFile() == "/work/home/a.txt" &&
               !dialog->property("visible").toBool();
    }, "Space collapses panel only");
    focus("columnsPreviewToggle", "focus toggle again");
    key(Qt::Key_Space);
    preview("a.txt", "First panel: cedar", "Space reloads current file");
    focus("columnsPreviewText", "Tab to preview text");
    preview("a.txt", "First panel: cedar", "focused text");
    check(w->grabWindow().save("/work/focused.png"), "focused frame");
    fprintf(stderr, "PASS sidebar-preview Home Down Up Tab Space Space Tab\n");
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
