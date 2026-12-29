// REQ-KBD-131 §8.2.4. No programmatic focus, model writes or pointer events.
#include "../cancel-routes/progress_frame.h"
#include <QAbstractItemModel>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *hit = visible(child, name)) return hit;
    return nullptr;
}

static void exercise(QQuickWindow *w, QAbstractItemModel *folder) {
    auto item = [&](const QString &name) { return visible(w->contentItem(), name); };
    auto service = [&] { return w->findChild<QObject *>("storageModel"); };
    auto idle = [&] { return service() && !service()->property("busy").toBool(); };
    auto fail = [&](const QString &step) {
        std::fprintf(stderr, "FAIL keyboard volume step=%s focus=%s error=%s\n", qPrintable(step),
                     w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                     service() ? qPrintable(service()->property("failure").toString()) : "-");
        std::_Exit(91);
    };
    auto wait = [&](auto predicate, const QString &step) {
        if (!QTest::qWaitFor(predicate, 6000)) fail(step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    static ProgressFrame frame;
    auto press = [&](const QString &name, Qt::Key code = Qt::Key_Space) {
        wait([&] { return item(name) && item(name)->isEnabled(); }, name);
        if (name == "storageButton") {
            auto *places = w->findChild<QObject *>("placesModel");
            wait([&] { return places && places->property("ready").toBool()
                && !places->property("busy").toBool(); }, "places");
            key(Qt::Key_F6);
            wait([&] { return item("placesList") && item("placesList")->hasActiveFocus(); }, "places list");
            key(Qt::Key_Backtab, Qt::ShiftModifier);
            wait([&] { return item(name) && item(name)->hasActiveFocus(); }, name);
        }
        for (int i = 0; i < 128; ++i) {
            if (item(name) && item(name)->isEnabled() && item(name) == w->activeFocusItem()) {
                if (name == "openVolume-0" && !frame.clock.isValid())
                    frame.start(w, [w](const char *id) { return visible(w->contentItem(), id); },
                                "serverStatus", "serverConnect", QStringLiteral("Waiting for the system…"));
                key(code);
                return;
            }
            key(Qt::Key_Tab);
        }
        fail(name);
    };
    const auto home = qEnvironmentVariable("HOME");
    auto location = [&](const QString &path) {
        return !folder->property("busy").toBool() && !folder->property("refreshing").toBool()
            && folder->property("location").toString() == path
            && folder->property("listingFailure").toString().isEmpty();
    };
    wait([&] { return location(home); }, "home");
    press("storageButton");
    auto devices = [&] { return QJsonDocument::fromJson(service()->property("devices").toByteArray()).array(); };
    if (qEnvironmentVariableIsSet("HICS_KBD_CAMERA")) {
        if (!QFile::exists("/picker-guest") || home != "/var/tmp/dpfm/mtp-keys/home") fail("guest");
        QString camera;
        wait([&] {
            if (!idle()) return false;
            const auto rows = devices();
            for (qsizetype i = 0; i < rows.size(); ++i) {
                if (rows.at(i).toObject()["mtp"].toBool()) {
                    camera = "cameraImport-" + QString::number(i);
                    return true;
                }
            }
            return false;
        }, "USB camera");
        press(camera);
        for (const QString &name : {QString("DCIM"), QString("Album"), QString("camera.txt")}) {
            QString row;
            wait([&] {
                if (!idle()) return false;
                const auto listing = QJsonDocument::fromJson(service()->property("remote").toByteArray()).object();
                if (listing["scheme"].toString() != "mtp") return false;
                const auto files = listing["items"].toArray();
                for (qsizetype i = 0; i < files.size(); ++i) {
                    const auto file = files.at(i).toObject();
                    if (file["label"].toString() == name && file["folder"].toBool() == (name != "camera.txt")) {
                        row = (name == "camera.txt" ? "downloadRemote-" : "remoteItem-") + QString::number(i);
                        return true;
                    }
                }
                return false;
            }, name);
            press(row, name == "camera.txt" ? Qt::Key_Space : name == "Album" ? Qt::Key_Enter : Qt::Key_Return);
        }
        wait([&] {
            QFile file(home + "/camera.txt");
            return idle() && service()->property("failure").toString().isEmpty()
                && file.open(QIODevice::ReadOnly) && file.readAll() == "nested";
        }, "nested download");
        std::fprintf(stderr, "PASS: keyboard MTP DCIM/Album/camera.txt\n");
    } else {
        const auto bus = "unix:path=" + QFileInfo(home).absolutePath() + "/mock-bus";
        if (qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS") != bus) fail("private UDisks bus");
        auto fixture = [&](bool mounted) {
            if (!idle()) return false;
            const auto list = devices();
            const auto row = list.isEmpty() ? QJsonObject() : list.first().toObject();
            return row["id"].toString() == "/org/freedesktop/UDisks2/block_devices/test"
                && row["label"].toString() == "Test volume" && row["uri"].toString().isEmpty() != mounted;
        };
        auto problem = [&](const QString &expected) {
            return idle() && service()->property("failure").toString() == expected;
        };
        wait([&] { return fixture(false); }, "private volume");
        press("openVolume-0");
        const auto marker = QFileInfo(home).absolutePath() + "/mount-pending";
        wait([&] { return !idle() && QFile::exists(marker) && frame.heldPastDeadline(); }, "mount held");
        if (!item("serverConnect") || item("serverConnect")->property("text").toString() != "Cancel") fail("cancel label");
        press("serverConnect");
        wait([&] { return problem("") && location(home) && fixture(false); }, "cancel mount");
        frame.report("mount", "keyboard");
        for (int attempt = 0; attempt < 3; ++attempt) {
            press("openVolume-0");
            if (attempt < 2)
                wait([&] { return problem("denied") && location(home) && fixture(false); }, "denied");
        }
        wait([&] {
            const int uri = folder->roleNames().key("entryUri", -1);
            return location(home + "/Volume") && folder->rowCount() == 1 && uri >= 0
                && folder->index(0, 0).data(uri).toString() == QUrl::fromLocalFile(home + "/Volume/test.txt").toString();
        }, "mounted file");
        wait([&] { return !w->property("anyModalOpen").toBool() && item("folderView") && item("folderView")->hasActiveFocus(); }, "mount dialog closed");
        key(Qt::Key_Up, Qt::AltModifier);
        wait([&] { return location(home); }, "return home");
        press("storageButton");
        wait([&] { return fixture(true); }, "mounted volume");
        press("unmountVolume-0");
        wait([&] { return problem("busy") && fixture(true); }, "busy");
        press("unmountVolume-0");
        wait([&] { return problem("") && fixture(false); }, "unmounted");
        press("unmountVolume-0");
        wait([&] {
            if (!problem("")) return false;
            for (const auto &device : devices())
                if (device.toObject()["id"].toString() == "/org/freedesktop/UDisks2/block_devices/test")
                    return false;
            return true;
        }, "ejected");
        std::fprintf(stderr, "PASS: keyboard mount denied retry busy unmount eject\n");
    }
    qApp->quit();
}

static void start() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            if (view && view->hasActiveFocus() && folder) {
                timer->stop();
                exercise(w, folder);
                return;
            }
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
