// REQ-KBD-001. Real key events only. The wrapper supplies isolated XDG roots.
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <sys/stat.h>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QQuickItem *view, const QByteArray &mode) {
    auto fail = [&](QString why) {
        fprintf(stderr, "FAIL panel %s %s\n", mode.constData(), qPrintable(why));
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto focus = [&] { return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString(); };
    auto wait = [&](auto test, const char *why) {
        if (!QTest::qWaitFor(test, 5000))
            fail(QString("%1 focus=%2").arg(why, focus()));
    };
    auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, k, mods);
        QCoreApplication::processEvents();
    };
    auto reach = [&](QString name) {
        for (int i = 0; i < 100 && focus() != name; ++i)
            key(Qt::Key_Tab);
        if (focus() != name || !w->activeFocusItem()->isVisible() ||
            !w->activeFocusItem()->isEnabled())
            fail("Tab missed " + name + " at " + focus());
    };
    auto press = [&](QString name) { reach(name); key(Qt::Key_Space); };
    auto shown = [&](QString name) {
        auto *o = w->findChild<QObject *>(name);
        return o && o->property("visible").toBool();
    };
    auto read = [](QString path) {
        QFile f(path);
        return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
    };
    if (mode == "dismiss") {
        wait([&] { return shown("reviewTelemetry") && view->hasActiveFocus(); }, "first run");
        key(Qt::Key_L, Qt::ControlModifier);
        wait([&] { return focus() == "addressField"; }, "navigation before consent");
        key(Qt::Key_Escape);
        wait([&] { return view->hasActiveFocus(); }, "return from address");
        if (!w->grabWindow().save("/work/first-run.png")) fail("capture");
        press("dismissTelemetry");
        wait([&] { return !shown("reviewTelemetry") && !shown("telemetryDialog") &&
            view->hasActiveFocus(); }, "dismiss invitation");
        if (read("/work/config/hics-fm/config.toml").contains("[telemetry]"))
            fail("dismiss wrote a consent decision");
    } else if (mode == "consent") {
        wait([&] { return shown("reviewTelemetry") && view->hasActiveFocus(); }, "nonmodal offer");
        if (shown("telemetryDialog")) fail("unexpected consent modal");
        press("reviewTelemetry");
        wait([&] { return focus() == "telemetryChoice"; }, "consent focus");
        if (w->activeFocusItem()->property("checked").toBool()) fail("unexpected opt-in");
        press("saveTelemetry");
        wait([&] { return !shown("telemetryDialog") && view->hasActiveFocus() &&
            read("/work/config/hics-fm/config.toml").contains("enabled = false"); }, "decline");
    } else if (mode == "properties" || mode == "permissions") {
        key(Qt::Key_Home);
        key(Qt::Key_Return, Qt::AltModifier);
        wait([&] { return focus() == "propertiesClose" && shown("showNameBytes"); }, "properties");
        if (mode == "properties") {
            press("showNameBytes");
            wait([&] {
                auto *field = w->findChild<QObject *>("nameBytesField");
                return shown("nameBytesField") && field &&
                    field->property("value").toString().remove(' ').toLower() == "612e747874";
            }, "a.txt bytes");
            press("showNameBytes");
            wait([&] { return !shown("nameBytesField"); }, "hide bytes");
            press("propertiesChecksumButton");
            wait([&] {
                auto *field = w->findChild<QObject *>("propertiesChecksum");
                return shown("propertiesChecksum") && field &&
                    field->property("value").toString().toLower().contains("e3069283");
            }, "CRC32C");
            press("propertiesLayoutToggle");
            wait([&] { return shown("propertiesRegionsField"); }, "layout");
        } else {
            press("changeOwner");
            wait([&] { return shown("ownershipEditor"); }, "owner");
            press("ownershipCancel");
            wait([&] { return !shown("ownershipEditor"); }, "owner cancelled");
            press("clearSpecialBitsButton");
            wait([&] {
                struct stat st{};
                return !stat("/work/home/a.txt", &st) && (st.st_mode & 07777) == 0600;
            }, "clear sticky bit");
            reach("octalField");
            key(Qt::Key_A, Qt::ControlModifier);
            for (char c : QByteArray("640")) QTest::keyClick(w, c);
            key(Qt::Key_Return);
            wait([&] {
                struct stat st{};
                return !stat("/work/home/a.txt", &st) && (st.st_mode & 07777) == 0640;
            }, "apply mode");
        }
        key(Qt::Key_Escape);
        wait([&] { return view->hasActiveFocus() && !shown("propertiesDialog"); }, "properties exit");
    } else {
        const QString file = "/work/data/Trash/files/a.txt";
        const QString info = "/work/data/Trash/info/a.txt.trashinfo";
        const auto original = read(info);
        key(Qt::Key_Delete, Qt::ControlModifier | Qt::AltModifier);
        wait([&] { return focus() == "trashPanelClose" && !shown("trashListingStatus"); }, "trash");
        if (mode == "conflict") {
            auto *dialog = w->findChild<QObject *>("trashRestoreConflict");
            for (bool commit : {false, true}) {
                press("trashRestore-0");
                wait([&] {
                    return dialog && dialog->property("opened").toBool() && w->activeFocusItem() &&
                           w->activeFocusItem()->property("text").toString() == "Cancel";
                }, "conflict defaults to Cancel");
                if (read(file) != "123456789" || read(info) != original ||
                    read("/work/home/a.txt") != "occupied" ||
                    QFile::exists("/work/home/a (restored).txt"))
                    fail("unexpected conflict mutation");
                if (commit) press("trashRestoreAlternative");
                else key(Qt::Key_Escape);
                wait([&] { return !shown("trashRestoreConflict") && focus() == "trashPanelClose"; },
                     "conflict exit");
            }
        } else if (mode == "restore") {
            press("trashRestore-0");
            wait([&] { return read("/work/home/a.txt") == "123456789"; }, "restore");
        } else {
            const bool all = mode == "empty";
            const QString button = all ? "trashEmptyButton" : "trashPurge-0";
            const QString cancel = all ? "trashEmptyCancel" : "trashPurgeCancel";
            const QString confirm = all ? "trashEmptyConfirmButton" : "trashPurgeConfirmButton";
            auto *dialog = w->findChild<QObject *>(all ? "trashEmptyConfirm" : "trashPurgeConfirm");
            if (!dialog) fail("missing confirmation");
            for (bool commit : {false, true}) {
                press(button);
                wait([&] { return dialog->property("opened").toBool() && focus() == cancel; },
                     commit ? "second safe default" : "first safe default");
                if (read(file) != "123456789" || original.isEmpty() || read(info) != original)
                    fail("premature deletion");
                if (commit) press(confirm);
                else {
                    key(Qt::Key_Escape);
                    wait([&] {
                        return !dialog->property("visible").toBool() &&
                               focus() == (all ? button : "trashRestore-0");
                    }, "cancel returns to row or empty action");
                }
            }
        }
        wait([&] { return !QFile::exists(file) && !QFile::exists(info); }, "trash pair");
        wait([&] { return !shown("trashPurgeProgress") && !shown("trashRestoreProgress") &&
                          !shown("trashListingStatus") && !shown("trashPurgeConfirm") &&
                          !shown("trashEmptyConfirm") && focus() == "trashPanelClose"; },
             "trash completion");
        press("trashPanelClose");
        wait([&] { return view->hasActiveFocus(); }, "trash exit");
    }
    fprintf(stderr, "PASS panel %s\n", mode.constData());
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            const auto mode = qgetenv("PANEL_CASE");
            if (!view || !w->isVisible() || (!view->hasActiveFocus() && mode != "consent")) continue;
            timer->stop();
            exercise(w, view, mode);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
