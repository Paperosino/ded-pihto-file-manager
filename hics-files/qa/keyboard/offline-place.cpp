// REQ-KBD-131 / SRC-102. No direct dispatch, mouse or focus injection.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *places, QAbstractItemModel *folder) {
    const auto phase = qgetenv("CASE");
    const QString remote = "sftp://127.0.0.1:2222/docs";
    auto item = [&](const char *name) -> QQuickItem * {
        for (auto *i : w->findChildren<QQuickItem *>(QString::fromLatin1(name)))
            if (i->isVisible())
                return i;
        return nullptr;
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    auto wait = [&](auto condition, const char *why) {
        if (QTest::qWaitFor(condition, 8000))
            return;
        auto *service = w->findChild<QObject *>("storageModel");
        fprintf(stderr, "FAIL offline-place phase=%s step=%s focus=%s ready=%d busy=%d failure=%s rows=%d\n",
                phase.constData(), why,
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                int(places->property("ready").toBool()), int(places->property("busy").toBool()),
                service ? qPrintable(service->property("failure").toString()) : "-", folder->rowCount());
        fflush(stderr);
        std::exit(1);
    };
    auto reach = [&](const char *name) {
        wait([&] { return item(name) && item(name)->isEnabled(); }, name);
        auto focused = [&] { return item(name) && item(name)->hasActiveFocus() && item(name)->isEnabled(); };
        for (int i = 0; i < 100 && !focused(); ++i)
            key(Qt::Key_Tab);
        wait(focused, name);
    };
    auto type = [&](const QString &text) {
        key(Qt::Key_A, Qt::ControlModifier);
        for (char c : text.toLatin1())
            QTest::keyClick(w, c);
    };
    const int role = folder->roleNames().key("entryUri", -1);
    auto local = [&] {
        return role >= 0 && !folder->property("busy").toBool() && !folder->property("refreshing").toBool() &&
               folder->property("location").toString() == "/work/home" && folder->rowCount() == 1 &&
               folder->index(0, 0).data(role).toString() == "file:///work/home/local" &&
               folder->property("listingFailure").toString().isEmpty() &&
               folder->property("error").toString().isEmpty();
    };
    auto stable = [&] {
        return local() && places->property("ready").toBool() && !places->property("busy").toBool() &&
               places->property("error").toString().isEmpty();
    };
    auto favorite = [&]() -> QJsonObject {
        const auto entries = QJsonDocument::fromJson(places->property("entries").toByteArray()).array();
        for (const auto &entry : entries) {
            const auto o = entry.toObject();
            if (o["uri"].toString() == remote && !o["bookmarkId"].toString().isEmpty())
                return o;
        }
        return {};
    };
    auto pinned = [&] {
        auto *pin = item("pinServerFavorite"), *address = item("serverAddress");
        return stable() && !favorite().isEmpty() && pin && pin->property("checked").toBool() &&
               !pin->isEnabled() && address && address->property("text").toString() == remote;
    };
    auto close = [&] {
        key(Qt::Key_Escape);
        wait([&] { return !item("serverAddress") && view->hasActiveFocus() && stable(); }, "close storage");
    };
    wait([&] { return stable() && view->hasActiveFocus(); }, "local sentinel");
    auto list = [&] { return item("placesList"); };
    auto focusPlaces = [&] {
        key(Qt::Key_F6);
        wait([&] { return list() && list()->hasActiveFocus(); }, "places");
    };
    if (phase == "pin") {
        wait([&] { return favorite().isEmpty(); }, "initial favorites");
        // The footer entry follows the populated Places list in tab order.
        focusPlaces();
        key(Qt::Key_Tab);
        wait([&] {
            auto *storage = item("storageButton");
            return storage && storage->isEnabled() && storage->hasActiveFocus();
        }, "storageButton");
        key(Qt::Key_Space);
        reach("serverAddress");
        type(remote);
        reach("pinServerFavorite");
        key(Qt::Key_Space);
        wait(pinned, "pin exact address once");
        close();
    } else {
        const auto expected = phase == "remove" ? QString("renamed") : remote.mid(7);
        wait([&] { return favorite()["label"].toString() == expected; }, "saved remote label");
        const QString id = "place-" + favorite()["id"].toString();
        auto selected = [&] {
            auto *row = list() ? list()->property("currentItem").value<QQuickItem *>() : nullptr;
            if (!row || !list()->hasActiveFocus())
                return false;
            for (auto *child : row->childItems())
                if (child->isVisible() && child->objectName() == id)
                    return true;
            return false;
        };
        auto locate = [&] {
            focusPlaces();
            key(Qt::Key_Home);
            const int count = list()->property("count").toInt();
            for (int i = 1; i < count && !selected(); ++i) {
                key(Qt::Key_Down);
                wait(
                    [&] {
                        return list() && list()->property("currentIndex").toInt() == i &&
                               list()->property("currentItem").value<QQuickItem *>();
                    },
                    "next place");
            }
            wait(selected, "focused saved SFTP row");
        };
        auto menuAction = [&](const char *label) {
            key(Qt::Key_F10, Qt::ShiftModifier);
            QObject *menu = nullptr;
            wait(
                [&] {
                    for (auto *candidate : w->findChildren<QObject *>("placeMenu"))
                        if (candidate->property("opened").toBool()) {
                            menu = candidate;
                            return true;
                        }
                    return false;
                },
                "place menu");
            auto onCommand = [&] {
                auto *list = menu->property("contentItem").value<QQuickItem *>();
                auto *row = list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
                return row && row->isVisible() && row->isEnabled() && row->hasActiveFocus()
                       && row->property("text").toString() == label;
            };
            for (int i = 0; i <= menu->property("count").toInt() && !onCommand(); ++i)
                key(Qt::Key_Down);
            wait(onCommand, label);
            key(Qt::Key_Return);
            wait([&] { return !menu->property("visible").toBool(); }, "menu dismissed");
        };
        locate();
        if (phase == "offline") {
            menuAction("Open");
            auto *service = w->findChild<QObject *>("storageModel");
            auto error = [&] {
                auto *label = item("storageError");
                if (!label || label->width() <= 0 || label->height() <= 0 ||
                    !QRectF(QPointF(), w->size()).contains(label->mapToScene(label->boundingRect().center())))
                    return QString();
                return label->property("text").toString().trimmed();
            };
            auto idle = [&] {
                return service && !service->property("busy").toBool() &&
                       !service->property("waiting").toBool() && pinned();
            };
            wait(
                [&] {
                    return idle() && service->property("failure").toString() == "signIn" &&
                           !error().isEmpty();
                },
                "login prompt with local folder intact");
            auto prompt = error();
            reach("remoteUser");
            type("fixture");
            key(Qt::Key_Return);
            reach("remoteSecret");
            type("unused");
            reach("serverConnect");
            key(Qt::Key_Space);
            wait(
                [&] {
                    if (!idle() || error().isEmpty() || error() == prompt)
                        return false;
                    const auto failure = service->property("failure").toString();
                    return (failure == "offline" && error().contains("Server unreachable")) ||
                           (failure == "connection" && error().contains("Could not connect")) ||
                           (failure == "refused" && error().contains("server refused the connection"));
                },
                "visible network error, retained pin and local folder");
            if (!w->grabWindow().save("/work/error.png"))
                std::exit(3);
            fprintf(stderr, "SFTP failure %s\n", qPrintable(service->property("failure").toString()));
            close();
            locate();
            menuAction("Rename bookmark");
            wait(
                [&] {
                    return item("bookmarkName") && item("bookmarkName")->hasActiveFocus() &&
                           item("bookmarkName")->property("text").toString() == expected;
                },
                "rename");
            type("renamed");
            key(Qt::Key_Return);
            wait([&] { return stable() && selected() && favorite()["label"].toString() == "renamed"; },
                 "rename and return to same row");
            menuAction("Move up");
            wait([&] { return stable() && selected() && favorite()["bookmarkIndex"].toInt(-1) == 0; },
                 "move above local favorite");
        } else if (phase == "remove") {
            wait([&] { return favorite()["bookmarkIndex"].toInt(-1) == 0; }, "saved order");
            menuAction("Move down");
            wait([&] { return stable() && selected() && favorite()["bookmarkIndex"].toInt(-1) == 1; },
                 "move below local favorite");
            menuAction("Remove bookmark");
            wait([&] { return stable() && favorite().isEmpty() && list() && list()->hasActiveFocus(); },
                 "remove remote only and retain list focus");
            const int last = list()->property("count").toInt() - 1;
            if (last < 1)
                std::exit(4);
            const int next = list()->property("currentIndex").toInt() == 0 ? last : 0;
            key(next == 0 ? Qt::Key_Home : Qt::Key_End);
            wait([&] {
                return stable() && favorite().isEmpty() && list() && list()->hasActiveFocus() &&
                       list()->property("currentIndex").toInt() == next &&
                       list()->property("currentItem").value<QQuickItem *>();
            }, "navigate surviving places after removal");
        } else {
            std::exit(2);
        }
    }
    fprintf(stderr, "offline-place verified %s\n", phase.constData());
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
            auto *places = w->findChild<QObject *>("placesModel");
            if (!view || !view->hasActiveFocus() || !folder || !places)
                continue;
            timer->stop();
            exercise(w, view, places, folder);
            return;
        }
    });
    timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
