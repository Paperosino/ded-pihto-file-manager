// REQ-KBD-131 / NAV-104,107. Only QTest key events drive the application.
#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static const QString home = QStringLiteral("/work/home");
static const QString proof = QStringLiteral("/work/proof/");

static void run(QQuickWindow *w, QAbstractItemModel *folder, QQuickItem *view) {
    auto focus = [&] { return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString(); };
    auto location = [&] { return folder->property("location").toString(); };
    auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
    auto wait = [&](auto condition, const char *why, int limit = 6000) {
        if (QTest::qWaitFor(condition, limit))
            return;
        fprintf(stderr,
                "FAIL layout %s pid=%lld focus=%s location=%s rows=%d busy=%d "
                "orthodox=%d split=%d secondary=%d spatial=%d\n",
                why, static_cast<long long>(QCoreApplication::applicationPid()), qPrintable(focus()),
                qPrintable(location()), folder->rowCount(), int(folder->property("busy").toBool()),
                int(w->property("orthodoxLayout").toBool()), int(w->property("splitOpen").toBool()),
                int(w->property("secondaryActive").toBool()), int(w->property("spatialMode").toBool()));
        fflush(stderr);
        std::exit(1);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto type = [&](const QByteArray &text) {
        for (char c : text)
            QTest::keyClick(w, c);
    };
    auto stable = [](QObject *model, const QString &path) {
        return model && model->property("location").toString() == path && !model->property("busy").toBool() &&
               !model->property("refreshing").toBool() && !model->property("sorting").toBool() &&
               model->property("listingFailure").toString().isEmpty() &&
               model->property("error").toString().isEmpty();
    };
    const int role = folder->roleNames().key("entryUri", -1);
    auto row = [&](int i) { return folder->index(i, 0).data(role).toUrl().toLocalFile(); };
    auto command = [&](const char *term, const char *code) {
        auto *palette = w->findChild<QObject *>("commandPalette");
        key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        wait([&] { return palette && palette->property("opened").toBool() && focus() == "commandQuery"; },
             "palette");
        type(term);
        wait([&] { return palette->property("selectedCode").toString() == code; }, code);
        key(Qt::Key_Return);
        wait([&] { return !palette->property("visible").toBool(); }, "dismiss palette");
    };
    auto tabTo = [&](const char *name, bool reverse = false) {
        for (int i = 0; i < 32 && focus() != name; ++i)
            key(reverse ? Qt::Key_Backtab : Qt::Key_Tab, reverse ? Qt::ShiftModifier : Qt::NoModifier);
        wait([&] { return focus() == name && w->activeFocusItem()->isEnabled(); }, name);
    };
    auto record = [&](const QString &name, const QString &path, const QString &entry) {
        QFile file(proof + name + ".pending");
        const auto data =
            QJsonDocument(QJsonObject{{"pid", QCoreApplication::applicationPid()},
                                      {"path", path},
                                      {"entry", entry},
                                      {"session", qEnvironmentVariable("HICS_FM_VIEW_STORE_FILE")}})
                .toJson(QJsonDocument::Compact);
        if (!file.open(QIODevice::NewOnly | QIODevice::WriteOnly) || file.write(data) != data.size() ||
            !file.flush() || !file.rename(proof + name)) {
            fprintf(stderr, "FAIL duplicate or missing layout proof %s\n", qPrintable(name));
            std::exit(1);
        }
    };
    const auto args = QCoreApplication::arguments();
    const QStringList leaves{"a", "b", "c"};
    if (args.contains("--spatial")) {
        const auto path = QUrl(args.last()).toLocalFile();
        const auto leaf = path.section('/', -1);
        auto live = [&] {
            return role >= 0 && args.contains("--new-window") && leaves.contains(leaf) &&
                   path == home + "/" + leaf && w->isVisible() && w->isExposed() &&
                   w->property("spatialMode").toBool() && stable(folder, path) && folder->rowCount() == 1 &&
                   row(0) == path + "/" + leaf + ".txt";
        };
        wait(live, "spatial child contents");
        record(leaf + ".ready", location(), row(0));
        wait([&] { return QFile::exists(proof + "recheck"); }, "three siblings", 60000);
        wait(live, "spatial child still open");
        record(leaf + ".held", location(), row(0));
        wait([&] { return QFile::exists(proof + "release"); }, "parent release", 30000);
        wait(live, "spatial child at release");
        record(leaf + ".done", location(), row(0));
        qApp->quit();
        return;
    }
    wait(
        [&] {
            return role >= 0 && w->isActive() && view->hasActiveFocus() && stable(folder, home) &&
                   !w->property("splitOpen").toBool() && !w->property("orthodoxLayout").toBool() &&
                   !w->property("spatialMode").toBool();
        },
        "default single pane");
    if (qgetenv("CASE") == "orthodox") {
        command("keyboardedit", "keyboardEdit");
        auto *editor = w->findChild<QObject *>("keyEditor");
        wait(
            [&] {
                auto *list = item("shortcutList");
                return editor && editor->property("opened").toBool() && list && list->hasActiveFocus();
            },
            "shortcut editor");
        tabTo("scheme-orthodox", true);
        key(Qt::Key_Space);
        wait(
            [&] {
                return w->property("orthodoxLayout").toBool() && w->property("splitOpen").toBool() &&
                       item("folderViewSecondary");
            },
            "automatic split");
        key(Qt::Key_Escape);
        auto *right = item("folderViewSecondary");
        auto *other = w->findChild<QAbstractItemModel *>("folderModelSecondary");
        wait(
            [&] {
                return !editor->property("visible").toBool() && stable(other, home) &&
                       (right->hasActiveFocus() || view->hasActiveFocus());
            },
            "close editor");
        if (view->hasActiveFocus())
            key(Qt::Key_F6);
        wait([&] { return right->hasActiveFocus() && w->property("secondaryActive").toBool(); },
             "right pane");
        auto open = [&](const char *path, QObject *model, QQuickItem *pane) {
            key(Qt::Key_L, Qt::ControlModifier);
            wait([&] { return focus() == "addressField"; }, "address");
            key(Qt::Key_A, Qt::ControlModifier);
            type(path);
            key(Qt::Key_Return);
            wait([&] { return pane->hasActiveFocus() && stable(model, path); }, path);
        };
        open("/work/home/b", other, right);
        key(Qt::Key_F6, Qt::ShiftModifier);
        wait([&] { return view->hasActiveFocus(); }, "left pane");
        open("/work/home/a", folder, view);
        key(Qt::Key_A, Qt::ControlModifier);
        wait(
            [&] {
                return folder->rowCount() == 1 && row(0) == home + "/a/payload.bin" &&
                       view->property("selectionCount").toInt() == 1 && stable(other, home + "/b") &&
                       other->rowCount() == 1;
            },
            "selected source and sibling");
        key(Qt::Key_F5);
        auto *dialog = w->findChild<QObject *>("copyDialog");
        auto *job = w->findChild<QObject *>("copyJob");
        wait(
            [&] {
                auto *path = item("copyDestinationPath"), *button = item("copyStart");
                if (!dialog || !job || !path || !button || !dialog->property("opened").toBool() ||
                    !button->isEnabled() || job->property("busy").toBool())
                    return false;
                const auto text = path->property("text").toString();
                return (text == home + "/b" || QUrl(text).toLocalFile() == home + "/b") &&
                       !QFile::exists(home + "/b/payload.bin");
            },
            "F5 destination before consent");
        tabTo("copyStart");
        key(Qt::Key_Space);
        wait(
            [&] {
                const auto report = QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
                return !job->property("busy").toBool() && report["copied"].toInt(-1) == 1 &&
                       report["failed"].toInt(-1) == 0 && report["skipped"].toInt(-1) == 0 &&
                       stable(folder, home + "/a") && stable(other, home + "/b") &&
                       QFile::exists(home + "/b/payload.bin");
            },
            "copy completed", 15000);
        fprintf(stderr, "layout verified orthodox\n");
    } else if (qgetenv("CASE") == "spatial") {
        key(Qt::Key_2, Qt::ControlModifier);
        wait(
            [&] {
                return view->property("mode").toString() == "list" && !view->property("switching").toBool();
            },
            "list cursor");
        command("name", "sortName");
        auto parent = [&] {
            return stable(folder, home) && view->hasActiveFocus() && folder->rowCount() == 3 &&
                   row(0) == home + "/a" && row(1) == home + "/b" && row(2) == home + "/c";
        };
        wait(parent, "ordered siblings");
        auto toggle = [&](bool enabled) {
            command("spatialmode", "spatialMode");
            wait([&] { return parent() && w->property("spatialMode").toBool() == enabled; }, "spatial mode");
        };
        toggle(true);
        key(Qt::Key_Home);
        for (int i = 0; i < leaves.size(); ++i) {
            if (i)
                key(Qt::Key_Down);
            wait([&] { return parent() && view->property("currentIndex").toInt() == i; }, "folder cursor");
            key(Qt::Key_Return);
            wait([&] { return parent() && QFile::exists(proof + leaves.at(i) + ".ready"); },
                 "separate directory window", 15000);
        }
        auto all = [&](const QString &suffix) {
            for (const auto &leaf : leaves)
                wait([&] { return QFile::exists(proof + leaf + suffix); }, qPrintable(suffix));
        };
        record("recheck", location(), row(0));
        all(".held");
        toggle(false);
        key(Qt::Key_Home);
        wait([&] { return parent() && view->property("currentIndex").toInt() == 0; }, "first sibling");
        key(Qt::Key_Return);
        wait(
            [&] {
                return stable(folder, home + "/a") && folder->rowCount() == 1 && row(0) == home + "/a/a.txt";
            },
            "same window after disabling spatial");
        record("release", location(), row(0));
        all(".done");
        fprintf(stderr, "layout verified spatial\n");
    } else {
        std::exit(2);
    }
    qApp->quit();
}

static void setup() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            if (!view || !folder || !folder->rowCount() || folder->property("busy").toBool())
                continue;
            timer->stop();
            run(w, folder, view);
            return;
        }
    });
    timer->start(80);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
