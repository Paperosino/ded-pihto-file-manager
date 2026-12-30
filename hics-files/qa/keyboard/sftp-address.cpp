// REQ-KBD-131 / NAV-108. Only send keys or invoke the installed CLI.
#include <QAbstractItemModel>
#include <QDBusConnectionInterface>
#include <QGuiApplication>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible())
        return nullptr;
    if (root->objectName() == name)
        return root;
    for (auto *child : root->childItems())
        if (auto *match = visible(child, name))
            return match;
    return nullptr;
}

static void exercise(QQuickWindow *w, QAbstractItemModel *folder) {
    const auto route = qgetenv("ROUTE");
    const auto uri = qgetenv("URI");
    const auto password = qgetenv("FIXTURE_SECRET");
    qunsetenv("FIXTURE_SECRET");
    auto item = [&](const char *name) { return visible(w->contentItem(), QString::fromLatin1(name)); };
    auto fail = [&](const char *step) {
        auto *model = w->findChild<QObject *>("storageModel");
        fprintf(stderr, "FAIL sftp-address route=%s step=%s focus=%s failure=%s\n",
                route.constData(), step,
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                model ? qPrintable(model->property("failure").toString()) : "-");
        fflush(stderr);
        std::_Exit(1);
    };
    auto wait = [&](auto condition, const char *step) {
        if (!QTest::qWaitFor(condition, 12000))
            fail(step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    auto type = [&](const QByteArray &text) {
        key(Qt::Key_A, Qt::ControlModifier);
        for (char c : text)
            QTest::keyClick(w, c);
    };
    wait([&] {
        return !folder->property("busy").toBool() && folder->rowCount() == 1 &&
               folder->property("location").toString() == "/work/home";
    }, "local folder");
    if (item("serverAddress") || password.isEmpty())
        fail("initial state");
    if (route == "address") {
        key(Qt::Key_L, Qt::ControlModifier);
        wait([&] { return item("addressField") && item("addressField")->hasActiveFocus(); }, "Ctrl+L");
        type(uri);
        if (!item("addressField") || item("addressField")->property("text").toByteArray() != uri)
            fail("typed URI");
        key(Qt::Key_Return);
    } else if (route == "cli") {
        auto *bus = QDBusConnection::sessionBus().interface();
        wait([&] {
            return bus && bus->servicePid("org.hics.Files").value() == QCoreApplication::applicationPid();
        }, "CLI owner");
        QProcess cli;
        cli.start("/cli", {"--open", QString::fromLatin1(uri)});
        wait([&] { return cli.state() == QProcess::NotRunning; }, "CLI reply");
        if (cli.error() == QProcess::FailedToStart || cli.exitStatus() != QProcess::NormalExit || cli.exitCode())
            fail("CLI exit");
    } else {
        fail("route");
    }
    auto correctAddress = [&] {
        return item("serverAddress") && item("serverAddress")->property("text").toByteArray() == uri;
    };
    wait([&] {
        auto *model = w->findChild<QObject *>("storageModel");
        return correctAddress() && model && !model->property("busy").toBool() &&
               !model->property("waiting").toBool() && model->property("failure").toString() == "signIn" &&
               item("remoteSecret") && item("remoteUser") && item("remoteUser")->isEnabled();
    }, "login prompt");
    for (int i = 0; i < 100 && item("remoteUser") && !item("remoteUser")->hasActiveFocus(); ++i)
        key(Qt::Key_Tab);
    if (!item("remoteUser") || !item("remoteUser")->hasActiveFocus())
        fail("Tab to username");
    type("fixture");
    key(Qt::Key_Return);
    wait([&] { return item("remoteSecret") && item("remoteSecret")->hasActiveFocus(); }, "password focus");
    type(password);
    key(Qt::Key_Return);
    wait([&] {
        auto *model = w->findChild<QObject *>("storageModel");
        if (!model || model->property("busy").toBool() || !model->property("failure").toString().isEmpty() ||
            !model->property("preliminary").toString().isEmpty() || item("serverAddress"))
            return false;
        const auto data = QJsonDocument::fromJson(model->property("remote").toByteArray()).object();
        const auto rows = data["items"].toArray();
        auto *row = item("remoteItem-0");
        auto *label = row ? visible(row, "remoteRowName") : nullptr;
        return data["scheme"] == "sftp" && !data["offline"].toBool() && data["available"] == "81920" &&
               data["used"] == "286720" && rows.size() == 1 && rows.first().toObject()["label"] == "read me.txt" &&
               label && label->property("text").toString() == "read me.txt" && item("remoteQuota");
    }, "online listing and quota");
    if (qEnvironmentVariableIsSet("KBD_BRIDGE")) {
        auto *model = w->findChild<QObject *>("storageModel");
        auto path = [&] { return model->property("bridgePath").toString(); };
        auto *button = item("mountRemote-0");
        if (!button || !button->isEnabled() || !path().isEmpty())
            fail("mount action");
        for (int i = 0; i < 100 && !button->hasActiveFocus(); ++i)
            key(Qt::Key_Tab);
        if (!button->hasActiveFocus())
            fail("Tab to mount");
        key(Qt::Key_Space);
        wait([&] { return !model->property("busy").toBool() && !path().isEmpty(); }, "mounted file");
        const auto mounted = path();
        if (!mounted.startsWith("/work/run/") || !mounted.endsWith("/read me.txt"))
            fail("mount path");
        QProcess reader;
        reader.start("/usr/bin/cat", {mounted});
        wait([&] { return reader.state() == QProcess::NotRunning; }, "external reader");
        if (reader.exitStatus() != QProcess::NormalExit || reader.exitCode() ||
            reader.readAllStandardOutput() != "local preview")
            fail("mounted contents");
        auto unmount = [&] {
            auto *focus = w->activeFocusItem();
            return focus && focus->property("text").toString() == "Unmount";
        };
        for (int i = 0; i < 100 && !unmount(); ++i)
            key(Qt::Key_Tab);
        if (!unmount())
            fail("Tab to unmount");
        key(Qt::Key_Space);
        wait([&] { return path().isEmpty() && !QFileInfo::exists(mounted); }, "unmount");
        fprintf(stderr, "PASS keyboard FUSE read and release\n");
    }
    fprintf(stderr, "verified %s %s read me.txt 81920 286720\n", route.constData(), uri.constData());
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
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            if (!view || !view->hasActiveFocus() || !folder)
                continue;
            timer->stop();
            exercise(w, folder);
            return;
        }
    });
    timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
