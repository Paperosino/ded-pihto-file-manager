// REQ-KBD-131 §8.2.4. No programmatic focus, model writes or pointer events.
#include "../cancel-routes/progress_frame.h"
#include <QAbstractItemModel>
#include <QDir>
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
#ifdef EJECT_PROBE
        w->grabWindow().save(qEnvironmentVariable("HOME") + "/../failure.png");
#endif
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
            key(Qt::Key_Tab);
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
#ifdef EJECT_PROBE
    if (qEnvironmentVariable("EJECT_CASE") == "busy") {
        key(Qt::Key_O, Qt::ControlModifier | Qt::AltModifier);
        wait([&] { return item("sidePreviewPanel"); }, "preview open");
    }
#endif
    press("storageButton");
    auto devices = [&] { return QJsonDocument::fromJson(service()->property("devices").toByteArray()).array(); };
#ifdef EJECT_PROBE
#include "../experience/eject.inc"
#endif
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
        wait([&] { return idle() && item("importJpeg"); }, "JPEG import");
        QElapsedTimer elapsed;
        elapsed.start();
        press("importJpeg");
        auto photos = [&] { return QDir(home).entryList({"photo-*.jpg"}, QDir::Files); };
        wait([&] {
            auto notice = service()->property("notice").toString();
            return !idle() && notice.startsWith("photos:") && notice.endsWith(":100") && !photos().isEmpty();
        }, "100 photos in flight");
        key(Qt::Key_Escape);
        wait([&] { return idle() && item("folderView") &&
                            item("folderView")->hasActiveFocus(); }, "cancel import and return");
        const auto partial = photos();
        if (partial.isEmpty() || partial.size() >= 100) fail("partial import");
        for (const auto &name : partial) {
            QFile photo(home + "/" + name);
            if (!photo.open(QIODevice::ReadOnly) ||
                photo.readAll() != "image-" + name.mid(6).chopped(4).toLatin1())
                fail("partial photo bytes");
        }
        std::fprintf(stderr, "MTP Escape after %lld ms, %lld of 100 photos\n",
                     static_cast<long long>(elapsed.elapsed()), static_cast<long long>(partial.size()));
        press("storageButton");
        wait([&] { return idle() && item(camera); }, "reopen camera");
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
        if (photos() != partial) fail("late publication after cancel");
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
        bool animated = false;
        QObject observer;
        QObject::connect(w, &QQuickWindow::afterAnimating, &observer, [&] {
            auto *label = item("driveRemovalStatus");
            if (label && label->mapToItem(label->parentItem(), QPointF()).y() > label->y())
                animated = true;
        });
        press("unmountVolume-0");
        auto text = [&](const char *id) {
            auto *label = item(id);
            return label ? label->property("text").toString() : QString();
        };
        auto status = [&] { return text("driveRemovalStatus"); };
        wait([&] { return problem("busy") && fixture(true) &&
            text("storageError").contains("drive is busy"); }, "busy");
        wait([&] {
            const auto state = service()->property("holderState").toString();
            return (state == "done" || state == "limited") && !text("driveHolders").isEmpty();
        }, "busy holder inspection");
        press("unmountVolume-0");
        wait([&] { return problem("") && fixture(false) &&
            status() == "Volume unmounted · Test volume"; }, "unmounted");
        press("unmountVolume-0");
        wait([&] { return problem("denied") && fixture(false) &&
            text("storageError").contains("Permission to manage the drive was denied") &&
            status().isEmpty(); }, "eject denied");
        if (!w->grabWindow().save(home + "/../denied.png")) fail("denial capture");
        press("unmountVolume-0");
        wait([&] { return problem("") && fixture(false) &&
            status().contains("drive state could not be verified"); }, "retained drive");
        press("unmountVolume-0");
        wait([&] { return QFile::exists(home + "/../eject-pending"); }, "pending bus call");
        QElapsedTimer hold;
        hold.start();
        wait([&] {
            if (idle() || devices().isEmpty() || !item("unmountVolume-0") ||
                item("unmountVolume-0")->isEnabled() ||
                status() != "Ejection requested · Test volume" ||
                text("serverStatus") != QStringLiteral("Waiting for the system…"))
                fail("lost pending drive or false success");
            return hold.elapsed() > 600;
        }, "pending drive");
        if (!animated || !w->grabWindow().save(home + "/../waiting.png")) fail("pending frame");
        QFile release(home + "/../eject-release");
        if (!release.open(QIODevice::NewOnly | QIODevice::WriteOnly)) fail("release");
        release.close();
        wait([&] {
            if (!problem("")) return false;
            for (const auto &device : devices())
                if (device.toObject()["id"].toString() == "/org/freedesktop/UDisks2/block_devices/test")
                    return false;
            return true;
        }, "ejected");
        if (status() != "Drive ejected · Test volume" || item("unmountVolume-0") ||
            !w->grabWindow().save(home + "/../ejected.png")) fail("unconfirmed ejection");
        std::fprintf(stderr, "PASS drive motion pending retained denied confirmed\n");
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
