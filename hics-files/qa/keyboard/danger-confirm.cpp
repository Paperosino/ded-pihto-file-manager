// REQ-KBD-001 §13 #107. Target only the disposable bwrap profile.
#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <sys/stat.h>

static void exercise(QQuickWindow *w, QQuickItem *view, QAbstractItemModel *model) {
    auto fail = [&](const char *why) {
        fprintf(stderr, "FAIL danger-confirm %s focus=%s rows=%d\n", why,
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                model->rowCount());
        fflush(stderr);
        std::_Exit(1);
    };
    auto wait = [&](auto condition, const char *why) {
        if (!QTest::qWaitFor(condition, 10000))
            fail(why);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    auto ready = [&] {
        return view->hasActiveFocus() && model->property("location").toString() == "/work/home" &&
               !model->property("busy").toBool() && !model->property("refreshing").toBool() &&
               !model->property("trashing").toBool();
    };
    struct stat target {};
    if (qgetenv("HOME") != "/work/home" || lstat("/work/home/a.test", &target) ||
        !S_ISREG(target.st_mode) || target.st_nlink != 1)
        fail("fixture");
    wait([&] { return ready() && model->rowCount() == 2; }, "two files");
    key(Qt::Key_Home);
    wait([&] { return view->property("selectionCount").toInt() == 1; }, "single selection");
    key(Qt::Key_Delete, Qt::ShiftModifier);
    auto *dialog = w->findChild<QObject *>("permanentDeleteDialog");
    if (!dialog)
        fail("missing confirmation");
    auto *cancel = dialog->findChild<QQuickItem *>("permanentDeleteCancel");
    auto *confirm = dialog->findChild<QQuickItem *>("permanentDeleteConfirm");
    auto *summary = dialog->findChild<QQuickItem *>("permanentDeleteSummary");
    QSignalSpy submissions(dialog, SIGNAL(confirmed(QString)));
    auto opened = [&] { return dialog->property("opened").toBool(); };
    wait([&] { return opened() && cancel && cancel->hasActiveFocus(); }, "default Cancel");
    const auto sources = dialog->property("sourcesJson").toString();
    const auto list = QJsonDocument::fromJson(sources.toUtf8()).array();
    if (!submissions.isValid() || !summary || !summary->isVisible() ||
        !summary->property("text").toString().contains("a.test") || list.size() != 1 ||
        list.first().toObject()["uri"] != "file:///work/home/a.test" ||
        list.first().toObject()["identity"].toObject()["inode"].toString() != QString::number(target.st_ino))
        fail("listed source identity");
    auto safe = [&] {
        return submissions.isEmpty() && QFile::exists("/work/home/a.test") &&
               QFile::exists("/work/home/b.test") && !model->property("trashing").toBool();
    };
    const auto mode = qgetenv("CASE");
    if (mode == "cancel") {
        key(Qt::Key_Return, Qt::ControlModifier);
        if (!safe())
            fail("Ctrl+Return on Cancel");
        if (opened())
            key(Qt::Key_Escape);
        wait([&] { return ready() && !dialog->property("visible").toBool() && safe(); }, "safe dismissal");
    } else {
        key(Qt::Key_Tab);
        wait([&] { return confirm && confirm->hasActiveFocus() && confirm->isEnabled(); }, "Tab to confirm");
        for (auto code : {Qt::Key_Return, Qt::Key_Enter}) {
            for (auto mods : {Qt::KeyboardModifiers(), Qt::ControlModifier | Qt::ShiftModifier}) {
                key(code, mods);
                if (!safe() || !opened() || !confirm->hasActiveFocus())
                    fail("plain Enter or extra modifier");
            }
        }
        const bool swapped = mode == "swap";
        if (swapped) {
            // Simulate an external replacement while the original identity is frozen.
            QFile replacement("/work/home/a.test");
            if (::rename("/work/home/a.test", "/work/saved") != 0 ||
                !replacement.open(QIODevice::WriteOnly | QIODevice::NewOnly) ||
                replacement.write("replacement") != 11 || !replacement.flush())
                fail("replace source");
        } else if (mode != "enter" && mode != "return")
            fail("invalid test mode");
        key(mode == "enter" ? Qt::Key_Enter : Qt::Key_Return, Qt::ControlModifier);
        wait([&] {
            if (!ready() || dialog->property("visible").toBool() || !QFile::exists("/work/home/b.test"))
                return false;
            const auto error = model->property("trashError").toString();
            const auto count = model->property("trashDone").toInt();
            if (swapped)
                return count == 0 && error.contains("The source has changed.") &&
                       QFile::exists("/work/home/a.test") && QFile::exists("/work/saved");
            return count == 1 && error.isEmpty() && model->rowCount() == 1 &&
                   !QFile::exists("/work/home/a.test");
        }, "delete and restore focus");
        if (submissions.size() != 1 || submissions.first().first().toString() != sources)
            fail("expected one frozen submission");
    }
    fprintf(stderr, "PASS danger-confirm %s\n", mode.constData());
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *model = w->findChild<QAbstractItemModel *>("folderModel");
            if (view && model && view->hasActiveFocus()) {
                timer->stop();
                exercise(w, view, model);
                return;
            }
        }
    });
    timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
