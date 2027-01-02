// REQ-KBD-131 §8.2.1–2. Drive the packaged window using keyboard events only.
#include <QAbstractItemModel>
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

static void exercise(QQuickWindow *w, QAbstractItemModel *folder, QQuickItem *view) {
    auto *sidebar = w->findChild<QQuickItem *>("widePlacesSidebar");
    auto *places = w->findChild<QObject *>("placesModel");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *palette = w->findChild<QObject *>("commandPalette");
    const int role = folder->roleNames().key("name", -1);
    if (!sidebar || !places || !query || !palette || role < 0) {
        fprintf(stderr, "FAIL missing Places, palette or name role\n");
        std::exit(1);
    }
    auto names = [&] {
        QStringList result;
        for (int i = 0; i < folder->rowCount(); ++i)
            result << folder->index(i, 0).data(role).toString().remove(QChar(0x2068)).remove(QChar(0x2069));
        return result.join(" ");
    };
    auto wait = [&](auto condition, const char *stage) {
        if (QTest::qWaitFor(condition, 5000)) return;
        fprintf(stderr, "FAIL %s focus=%s rows=%s selected=%s location=%s busy=%d import=%s error=%s\n",
                stage, w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                qPrintable(names()), qPrintable(palette->property("selectedCode").toString()),
                qPrintable(folder->property("location").toString()), int(places->property("busy").toBool()),
                qPrintable(places->property("importResult").toString()), qPrintable(places->property("error").toString()));
        fprintf(stderr, "window=%d viewFocus=%d field=%d descending=%d mixed=%d "
                        "folderBusy=%d refreshing=%d sorting=%d folderError=%s listingFailure=%s\n",
                int(w->isActive()), int(view->hasActiveFocus()), folder->property("sortField").toInt(),
                int(folder->property("sortDescending").toBool()), int(folder->property("mixDirectories").toBool()),
                int(folder->property("busy").toBool()), int(folder->property("refreshing").toBool()),
                int(folder->property("sorting").toBool()), qPrintable(folder->property("error").toString()),
                qPrintable(folder->property("listingFailure").toString()));
        fflush(stderr);
        std::exit(1);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto type = [&](const QByteArray &text) {
        for (char c : text) QTest::keyClick(w, c);
    };
    auto stable = [&] {
        return w->isActive() && !folder->property("busy").toBool() &&
               !folder->property("refreshing").toBool() && !folder->property("sorting").toBool() &&
               folder->property("error").toString().isEmpty() && folder->property("listingFailure").toString().isEmpty();
    };
    auto order = [&](bool mixed, bool descending, const char *expected) {
        wait([&] {
            return stable() && view->hasActiveFocus() && folder->property("sortField").toInt() == 0 &&
                   folder->property("mixDirectories").toBool() == mixed &&
                   folder->property("sortDescending").toBool() == descending && names() == expected;
        }, expected);
    };
    auto execute = [&](const char *term, const char *code) {
        key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        wait([&] { return palette->property("opened").toBool() && query->hasActiveFocus(); }, "palette");
        type(term);
        wait([&] { return palette->property("selectedCode").toString() == code; }, code);
        key(Qt::Key_Return);
        wait([&] { return !palette->property("visible").toBool(); }, "palette dismissed");
    };
    // A fresh profile sorts by modification time. Equal mtimes can mask that
    // distinction in the projected names, so explicitly request name sorting.
    wait([&] {
        return stable() && view->hasActiveFocus() && folder->rowCount() == 5 &&
               folder->property("sortField").toInt() == 2 &&
               !folder->property("sortDescending").toBool() && !folder->property("mixDirectories").toBool();
    }, "fresh profile sorted by modification time");
    execute("name", "sortName");
    order(false, false, "middle other file.2 file.10 zulu");
    execute("folders first", "foldersFirst");
    order(true, false, "file.2 file.10 middle other zulu");
    fprintf(stderr, "PASS mixed directories and numeric names\n");
    execute("ascending", "sortDirection");
    order(true, true, "zulu other middle file.10 file.2");
    fprintf(stderr, "PASS reversed natural order\n");

    auto *list = sidebar->findChild<QQuickItem *>("placesList");
    auto *field = sidebar->findChild<QQuickItem *>("placesSearch");
    auto *empty = sidebar->findChild<QQuickItem *>("placesNoMatches");
    auto *button = sidebar->findChild<QQuickItem *>("importBookmarksButton");
    auto *notice = sidebar->findChild<QQuickItem *>("bookmarkImportNotice");
    auto ready = [&] {
        return places->property("ready").toBool() && !places->property("busy").toBool() &&
               places->property("error").toString().isEmpty();
    };
    wait([&] { return ready() && list && field && empty && button && notice && sidebar->isVisible(); }, "sidebar");
    key(Qt::Key_F9);
    wait([&] { return !sidebar->isVisible() && view->hasActiveFocus(); }, "hide places");
    key(Qt::Key_P, Qt::ControlModifier | Qt::AltModifier);
    wait([&] { return sidebar->isVisible() && list->hasActiveFocus(); }, "show places");
    fprintf(stderr, "PASS places hide and return to list\n");
    auto reach = [&](QQuickItem *item, bool reverse) {
        wait([&] { return item->isVisible() && item->isEnabled(); }, qPrintable(item->objectName()));
        for (int i = 0; i < 32 && !item->hasActiveFocus(); ++i)
            key(reverse ? Qt::Key_Backtab : Qt::Key_Tab, reverse ? Qt::ShiftModifier : Qt::NoModifier);
        wait([&] { return item->hasActiveFocus(); }, qPrintable(item->objectName()));
    };
    auto bookmarks = [&] {
        QStringList rows;
        const auto entries = QJsonDocument::fromJson(places->property("entries").toByteArray()).array();
        for (const auto &entry : entries) {
            const auto row = entry.toObject();
            if (!row.value("bookmarkId").toString().isEmpty())
                rows << row.value("label").toString() + "=" + row.value("uri").toString();
        }
        rows.sort();
        return rows;
    };
    const QStringList expected{"Amber=file:///work/home/middle", "Violet=file:///work/home/other"};
    wait([&] { return bookmarks().isEmpty() && places->property("importResult").toString().isEmpty(); },
         "clean profile");
    for (const char *counts : {"2,1,1", "0,3,1"}) {
        reach(button, true);
        QSignalSpy frame(w, &QQuickWindow::frameSwapped);
        w->update();
        wait([&] { return !frame.isEmpty() && ready() && button->isVisible()
                          && button->isEnabled() && button->hasActiveFocus(); }, "import ready");
        QSignalSpy clicked(button, SIGNAL(clicked()));
        key(Qt::Key_Space);
        wait([&] { return clicked.size() == 1; }, "keyboard import click");
        auto *cancel = sidebar->findChild<QQuickItem *>("cancelBookmarkImport");
        auto *confirm = sidebar->findChild<QQuickItem *>("confirmBookmarkImport");
        wait([&] { return ready() && cancel && cancel->hasActiveFocus() && confirm; }, "preview");
        if (counts[0] == '2') {
            wait([&] { return bookmarks().isEmpty(); }, "preview wrote bookmarks");
            reach(confirm, false);
            key(Qt::Key_Space);
        } else {
            wait([&] { return !confirm->isVisible(); }, "no duplicate write");
            key(Qt::Key_Escape);
        }
        wait([&] { return !cancel->isVisible(); }, "review dismissed");
        wait([&] {
            return ready() && places->property("importResult").toString() == counts &&
                   notice->isVisible() && !notice->property("text").toString().isEmpty() && bookmarks() == expected;
        }, counts);
    }
    fprintf(stderr, "PASS GTK and KDE import twice with duplicates and skips\n");
    reach(field, false);
    const int before = list->property("count").toInt();
    type("zzqmissing");
    wait([&] { return field->hasActiveFocus() && empty->isVisible() &&
                      list->property("count").toInt() == 0; }, "empty places filter");
    key(Qt::Key_Escape);
    wait([&] { return field->hasActiveFocus() && field->property("text").toString().isEmpty() &&
                      !empty->isVisible() && before > 2 && list->property("count").toInt() == before; },
         "restore unfiltered list");
    type("violet");
    wait([&] { return list->property("count").toInt() == 1 && !empty->isVisible(); }, "unique label");
    key(Qt::Key_Tab);
    wait([&] { return list->hasActiveFocus() && list->property("currentIndex").toInt() == 0; }, "filtered row");
    key(Qt::Key_Return);
    wait([&] {
        QString uri;
        return stable() && folder->property("location").toString() == "/work/home/other" &&
               folder->rowCount() == 1 && names() == "stamp.txt" &&
               QMetaObject::invokeMethod(folder, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, 0)) &&
               uri == "file:///work/home/other/stamp.txt";
    }, "filtered target URI");
    if (list->hasActiveFocus()) key(Qt::Key_Escape);
    wait([&] { return view->hasActiveFocus(); }, "return from places");
    fprintf(stderr, "PASS empty filter escape and imported label navigation\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            auto *view = w->findChild<QQuickItem *>("folderView");
            if (!folder || !view || !view->hasActiveFocus() || !folder->rowCount()) continue;
            timer->stop();
            exercise(w, folder, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
