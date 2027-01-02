// REQ-KBD-131 / REQ-OPS-143. Only keyboard input drives the packaged UI.
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include "journal-command.h"

static void exercise(QQuickWindow *w, QQuickItem *view) {
    auto *dialog = w->findChild<QObject *>("recoveryDialog");
    auto *model = w->findChild<QObject *>("recoveryModel");
    auto *scroll = w->findChild<QQuickItem *>("recoveryScroll");
    if (!dialog || !model || !scroll || dialog->property("visible").toBool())
        qFatal("Missing or already open journal");
    const auto id = qEnvironmentVariable("OP_ID");
    const QString target = "file:///work/home/requested";
    auto key = [&](Qt::Key code) { QTest::keyClick(w, code); };
    auto wait = [&](auto condition, const char *why) {
        if (!QTest::qWaitFor(condition, 5000)) qFatal("Recovery: %s", why);
    };
    auto focused = [&](const char *name) {
        auto *item = w->activeFocusItem();
        return item && item->isVisible() && item->isEnabled() && item->objectName() == name;
    };
    auto tabTo = [&](const char *name) {
        for (int i = 0; i < 100 && !focused(name); ++i) key(Qt::Key_Tab);
        if (!focused(name)) qFatal("Journal command unreachable by Tab: %s", name);
    };
    if (prepareJournalCommand(w, [&](QQuickItem *) {
        tabTo("toolbarMore");
        key(Qt::Key_Space);
    })) {
        key(Qt::Key_Return);
    } else {
        tabTo("recoveryButton");
        key(Qt::Key_Space);
    }
    wait([&] {
        if (!dialog->property("opened").toBool() || model->property("busy").toBool() ||
            !model->property("error").toString().isEmpty()) return false;
        const auto rows = QJsonDocument::fromJson(model->property("entries").toString().toUtf8()).array();
        int matches = 0;
        for (const auto &row : rows)
            if (row.toObject().value("op").toString() == id &&
                row.toObject().value("target").toString() == target) ++matches;
        return rows.size() == 2 && matches == 1;
    }, "missing operation or incorrect destination");

    // The label and its review button are siblings in the same row.
    // Do not infer identity from the position in the journal.
    auto selected = [&] {
        if (!focused("reviewOperationButton")) return false;
        auto *column = w->activeFocusItem()->parentItem();
        if (!column) return false;
        for (auto *item : column->childItems()) {
            const auto lines = item->property("text").toString().split('\n');
            if (lines.size() != 3 || lines.first() != id || lines.last() != target ||
                !item->isVisible() || item->property("truncated").toBool()) continue;
            const auto label = item->mapRectToScene(item->boundingRect());
            const auto viewport = scroll->mapRectToScene(scroll->boundingRect());
            if (!label.isEmpty() && viewport.contains(label)) return true;
        }
        return false;
    };
    for (int i = 0; i < 40 && !selected(); ++i) key(Qt::Key_Tab);
    if (!selected() || !dialog->property("confirmId").toString().isEmpty())
        qFatal("No visible matching operation at keyboard focus");
    if (!w->grabWindow().save("/work/journal.png")) qFatal("Missing journal frame");
    // First Space only requests confirmation. Never send the second Space.
    key(Qt::Key_Space);
    wait([&] { return dialog->property("confirmId").toString() == id && selected(); },
         "focused action does not belong to requested operation");
    key(Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool() && view->hasActiveFocus(); },
         "Escape must restore file focus");
    fprintf(stderr, "journal keyboard op_id=%s\n", qPrintable(id));
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            auto *folder = w ? w->findChild<QObject *>("folderModel") : nullptr;
            if (!view || !view->hasActiveFocus() || !folder || folder->property("busy").toBool()
                || folder->property("count").toInt() != 1) continue;
            timer->stop();
            exercise(w, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
