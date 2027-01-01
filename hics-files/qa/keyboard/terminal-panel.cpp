// REQ-KBD-001 §13 #71/#72. Read receipts come from a real shell on a PTY.
#include <QAbstractItemModel>
#include <QFile>
#include <QDir>
#include <QGuiApplication>
#include <QImage>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <utility>

static QByteArray receipt(const QString &name) {
    QFile file("/work/" + name);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
}

static void run(QQuickWindow *window, QAbstractItemModel *model) {
    const auto route = qgetenv("ROUTE");
    auto *view = window->findChild<QQuickItem *>("folderView");
    auto panel = [&] { return window->findChild<QQuickItem *>("terminalPanel"); };
    auto visible = [&] { return panel() && panel()->isVisible(); };
    auto location = [&] { return model->property("location").toString(); };
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        fprintf(stderr, "FAIL terminal %s %s location=%s panel=%d focus=%s\n",
                route.constData(), step, qPrintable(location()), visible(),
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "-");
        window->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto wait = [&](auto predicate, const char *step) {
        check(QTest::qWaitFor(predicate, 8000), step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(window, code, mods);
    };
    const QByteArray target = "/work/home/target #71";
    auto atTarget = [&] {
        return location().toUtf8() == target && !model->property("busy").toBool() &&
               model->rowCount() == 1;
    };
    wait([&] { return view && view->hasActiveFocus() && location() == "/work/home" &&
                      model->rowCount() == 1 && !visible(); }, "initial view");
    key(Qt::Key_Home);
    key(Qt::Key_Return);
    wait([&] { return atTarget() && view->hasActiveFocus(); }, "enter child");
    if (route == "missing") {
        check(!panel(), "panel unexpectedly loaded");
        key(Qt::Key_T, Qt::ControlModifier | Qt::AltModifier);
        wait([&] {
            auto *label = window->findChild<QQuickItem *>("trashErrorLabel");
            return label && label->isVisible() && label->width() > 0 && label->height() > 0 &&
                   label->property("text").toString() ==
                       QStringLiteral("The terminal panel requires QMLTermWidget 2.0 for Qt 6.");
        }, "visible missing-module explanation");
        check(!panel() && atTarget() && view->hasActiveFocus(), "missing module keeps view focus");
        check(window->grabWindow().save("/work/missing.png"), "missing module frame");
    } else if (route == "external" || route == "external-alt") {
        check(!QFile::exists("/work/launched"), "no terminal before shortcut");
        if (route == "external-alt")
            key(Qt::Key_T, Qt::AltModifier);
        else
            key(Qt::Key_F4, Qt::ShiftModifier);
        wait([&] { return receipt("external.cwd") == target + '\n'; }, "kitty PTY cwd");
        const auto pid = receipt("kitty.pid").trimmed();
        check(pid.toInt() > 1, "kitty PID");
        wait([&] { return !QFile::exists("/proc/" + QString::fromLatin1(pid)); }, "kitty closed");
        check(!visible() && view->hasActiveFocus() && atTarget(), "external stays separate");
    } else {
        const auto toggle = Qt::ControlModifier | Qt::AltModifier;
        auto focused = [&] {
            return visible() && panel()->window() == window && panel()->width() > 0 &&
                   panel()->height() > 0 && window->activeFocusItem() &&
                   (panel() == window->activeFocusItem() || panel()->isAncestorOf(window->activeFocusItem()));
        };
        auto openPanel = [&] {
            if (route == "unbound") {
                key(Qt::Key_K, Qt::ControlModifier);
                auto *palette = window->findChild<QObject *>("commandPalette");
                wait([&] { return palette && palette->property("opened").toBool(); }, "palette open");
                for (char c : QByteArray("terminalpanel"))
                    QTest::keyClick(window, c);
                wait([&] { return palette->property("selectedCode").toString() == "terminalPanel"; },
                     "panel command selected");
                key(Qt::Key_Return);
            } else {
                key(Qt::Key_T, toggle);
            }
            wait(focused, "embedded panel focus");
        };
        openPanel();
        if (route == "link") {
#include "../experience/terminal-link.inc"
        }
        if (route == "exit" || route == "unbound") {
            int previous = 0;
            auto session = [&](const QByteArray &cwd) {
                int pid = 0;
                wait([&] {
                    pid = receipt("current.pid").trimmed().toInt();
                    return pid > 1 && pid != previous &&
                           receipt(QString::number(pid) + ".cwd") == cwd + '\n';
                }, "fresh interactive shell in expected directory");
                previous = pid;
                const QString proc = "/proc/" + QString::number(pid);
                const auto tty = QFile::symLinkTarget(proc + "/fd/0");
                check(tty.startsWith("/dev/pts/") && QFile::exists(tty), "live PTY slave");
                return std::make_pair(proc, tty);
            };
            auto first = session(target);
            if (route == "unbound") {
                QPointer<QQuickItem> hide(panel()->findChild<QQuickItem *>("terminalHide"));
                check(hide && hide->isVisible() && hide->property("text").toString().contains("F6"),
                      "unbound panel advertises local F6");
                key(Qt::Key_F6);
                wait([&] { return hide && hide->hasActiveFocus(); }, "local F6 reaches hide button");
                key(Qt::Key_Escape);
                wait([&] { return focused() && hide && !hide->hasActiveFocus(); }, "return to shell");
                key(Qt::Key_F6);
                wait([&] { return hide && hide->hasActiveFocus(); }, "hide button focused again");
                key(Qt::Key_Return);
                wait([&] { return !visible() && view->hasActiveFocus() && atTarget(); }, "unbound hide");
                openPanel();
                check(receipt("current.pid").trimmed().toInt() == previous &&
                      QFile::exists(first.first), "same shell after palette reopen");
            }
            // Readline must erase this word. Ctrl+W must not close the file manager.
            key(Qt::Key_X);
            key(Qt::Key_W, Qt::ControlModifier);
            key(Qt::Key_L, Qt::ControlModifier);
            check(focused() && atTarget(), "terminal owns Ctrl+W and Ctrl+L");
            auto finish = [&](const auto &identity, const QByteArray &command, bool crash) {
                QPointer<QQuickItem> old(panel());
                if (command.isEmpty()) {
                    key(Qt::Key_D, Qt::ControlModifier);
                } else {
                    for (char c : command)
                        QTest::keyClick(window, c);
                    key(Qt::Key_Return);
                }
                wait([&] { return !QFile::exists(identity.first); }, "shell process reaped");
                if (crash && old && focused())
                    key(Qt::Key_Escape);
                wait([&] {
                    return old.isNull() && !panel() && !QFile::exists(identity.second) &&
                           window->isVisible() && view->hasActiveFocus();
                }, "panel unloaded, PTY released, files focused");
                fprintf(stderr, "CHECK %s %s released\n", qPrintable(identity.first),
                        qPrintable(identity.second));
            };
            finish(first, "exit", false);
            check(atTarget(), "exit preserved directory");
            if (route == "exit") {
                key(Qt::Key_Up, Qt::AltModifier);
                wait([&] { return view->hasActiveFocus() && location() == "/work/home" &&
                                  !model->property("busy").toBool(); }, "parent folder");
                openPanel();
                const auto second = session("/work/home");
                for (char c : QByteArray("proof"))
                    QTest::keyClick(window, c);
                key(Qt::Key_Return);
                wait([&] { return receipt("typed.cwd") == "/work/home\n"; }, "fresh shell ready for EOF");
                finish(second, {}, false);
                openPanel();
                finish(session("/work/home"), "crash", true);
                check(location() == "/work/home", "post-crash location");
            }
            fprintf(stderr, "PASS terminal %s\n", route.constData());
            qApp->quit();
            return;
        }
        wait([&] { return receipt("start.cwd") == target + '\n'; }, "embedded PTY cwd");
        check(focused() && receipt("typed.cwd").isEmpty(), "before input");
        for (auto k : {Qt::Key_P, Qt::Key_R, Qt::Key_O, Qt::Key_O, Qt::Key_F, Qt::Key_Return})
            key(k);
        wait([&] { return receipt("typed.cwd") == target + '\n'; }, "shell accepted proof");
        // The shell can write the receipt before the PTY output is painted.
        // Look for both coloured cells and their contrasting glyphs in the same row.
        QImage frame;
        wait([&] {
            if (!focused())
                return false;
            frame = window->grabWindow();
            const auto corner = panel()->mapToScene(QPointF(0, 0));
            const auto ratio = frame.devicePixelRatio();
            const QRect area = QRectF(corner * ratio, panel()->size() * ratio).toAlignedRect()
                                   .intersected(frame.rect());
            for (int y = area.top(); y <= area.bottom(); ++y) {
                int red = 0, green = 0, light = 0, dark = 0, litInside = 0, darkInside = 0;
                for (int x = area.left(); x <= area.right(); ++x) {
                    const auto c = frame.pixelColor(x, y);
                    if (!green && c.red() > c.green() + 60 && c.red() > c.blue() + 40) {
                        ++red;
                        litInside = light;
                    } else if (red >= 20 && c.green() > c.red() + 45 && c.green() > c.blue() + 30) {
                        ++green;
                        darkInside = dark;
                    } else if (red && !green && c.lightness() > 200)
                        ++light;
                    else if (green && c.lightness() < 65)
                        ++dark;
                }
                if (red >= 20 && green >= 20 && litInside >= 3 && darkInside >= 3)
                    return true;
            }
            return false;
        }, "visible terminal command output");
        check(frame.save("/work/panel.png"), "panel frame");
        key(Qt::Key_T, toggle);
        wait([&] { return !visible() && view->hasActiveFocus() && atTarget(); }, "hide and restore");
        check(window->grabWindow().save("/work/closed.png"), "closed frame");
        check(receipt("resumed.cwd").isEmpty(), "no premature second command");
        key(Qt::Key_T, toggle);
        wait(focused, "resumed panel focus");
        for (auto k : {Qt::Key_A, Qt::Key_G, Qt::Key_A, Qt::Key_I, Qt::Key_N, Qt::Key_Return})
            key(k);
        wait([&] { return receipt("resumed.cwd") == target + '\n'; }, "same PTY shell resumed");
        key(Qt::Key_T, toggle);
        wait([&] { return !visible() && view->hasActiveFocus() && atTarget(); }, "second hide");
    }
    fprintf(stderr, "PASS terminal %s\n", route.constData());
    qApp->quit();
}

static void start() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *model = w->findChild<QAbstractItemModel *>("folderModel");
            if (model && !model->property("busy").toBool() && model->rowCount()) {
                timer->stop();
                run(w, model);
                return;
            }
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
