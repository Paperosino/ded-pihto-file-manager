// REQ-KBD-001. Observe identical targets in two fresh application sessions.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QImage>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

#include <QtDBus>
#include <sys/stat.h>

// A separate connection forces the real Unix FD transport on the isolated bus.
class PairPortal final : public QDBusVirtualObject {
public:
    int calls = 0;
    QString introspect(const QString &) const override { return {}; }
    bool handleMessage(const QDBusMessage &msg, const QDBusConnection &bus) override {
        if (msg.interface() == "org.freedesktop.DBus.Properties" && msg.member() == "Get" &&
            msg.arguments().value(0).toString() == "org.freedesktop.portal.OpenURI" &&
            msg.arguments().value(1).toString() == "version")
            return bus.send(msg.createReply(QVariant::fromValue(QDBusVariant(uint(3)))));
        if (msg.interface() != "org.freedesktop.portal.OpenURI" || msg.member() != "OpenFile")
            return false;
        const auto args = msg.arguments();
        const auto options = qdbus_cast<QVariantMap>(args.value(2));
        const auto fd = args.value(1).value<QDBusUnixFileDescriptor>();
        struct stat sent{}, expected{};
        if (++calls != 1 || !options.value("ask").toBool() || !fd.isValid() ||
            fstat(fd.fileDescriptor(), &sent) || stat("/work/home/z.txt", &expected) ||
            sent.st_dev != expected.st_dev || sent.st_ino != expected.st_ino)
            qFatal("wrong OpenFile descriptor or options");
        auto sender = msg.service().mid(1).replace('.', '_');
        const auto path = "/org/freedesktop/portal/desktop/request/" + sender + "/" +
                          options.value("handle_token").toString();
        auto response = QDBusMessage::createSignal(path, "org.freedesktop.portal.Request", "Response");
        response << uint(1) << QVariantMap{};
        return bus.send(msg.createReply(QVariant::fromValue(QDBusObjectPath(path)))) &&
               bus.send(response);
    }
};

static QQuickItem *rowAt(QQuickItem *pane, int index) {
    QQuickItem *row = nullptr;
    if (!pane || !QMetaObject::invokeMethod(pane, "itemAtIndex", qReturnArg(row),
                                            Q_ARG(int, index)))
        return nullptr;
    return row && row->isVisible() && row->height() > 0 ? row : nullptr;
}

static void run(QQuickWindow *w, QAbstractItemModel *model, QQuickItem *view) {
    PairPortal portal;
    auto bus = QDBusConnection::connectToBus(QDBusConnection::SessionBus, "pair-portal");
    if (!bus.registerVirtualObject("/org/freedesktop/portal/desktop", &portal) ||
        !bus.registerService("org.freedesktop.portal.Desktop"))
        qFatal("private portal unavailable");
    const auto input = qEnvironmentVariable("PAIR_INPUT");
    const bool keys = input == "keys";
    const auto uri = model->roleNames().key("entryUri", -1);
    const auto selected = model->roleNames().key("isSelected", -1);
    const QString home = "/work/home";
    auto url = [&](QString name) { return QUrl::fromLocalFile(home + "/" + name).toString(); };
    const QStringList pair{url("b.txt"), url("z.txt")};
    auto selection = [&] {
        QStringList result;
        for (int i = 0; i < model->rowCount(); ++i) {
            const auto idx = model->index(i, 0);
            if (idx.data(selected).toBool())
                result << idx.data(uri).toString();
        }
        return result;
    };
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        auto *list = view->findChild<QQuickItem *>("listViewport");
        fprintf(stderr, "list=%d visibleRow=%d focus=%d busy=%d sorting=%d switching=%d\n",
                !!list, !!rowAt(list, 2), view->hasActiveFocus(), model->property("busy").toBool(),
                model->property("sorting").toBool(), view->property("switching").toBool());
        for (int i = 0; i < model->rowCount(); ++i)
            fprintf(stderr, "row %d %s\n", i, qPrintable(model->index(i, 0).data(uri).toString()));
        fprintf(stderr, "FAIL %s %s location=%s selected=%s tree=%s focus=%s\n", qPrintable(input),
                step, qPrintable(model->property("location").toString()),
                qPrintable(selection().join("|")),
                qPrintable(view->property("treeCurrentUri").toString()),
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto expect = [&](auto predicate, const char *step) {
        check(QTest::qWaitFor(predicate, 8000), step);
    };
    auto ready = [&] {
        return view->hasActiveFocus() && !view->property("switching").toBool() &&
               !model->property("busy").toBool() && !model->property("sorting").toBool() &&
               !model->property("refreshing").toBool();
    };
    auto pane = [&](const char *name) { return view->findChild<QQuickItem *>(name); };
    auto center = [&](QQuickItem *item) {
        check(item && item->window() == w && item->isVisible() && item->isEnabled(),
              "click target");
        const auto point = item->mapToScene(item->boundingRect().center()).toPoint();
        check(QRect(QPoint(), w->size()).contains(point), "on-screen target");
        return point;
    };
    check((keys || input == "pointer") && uri >= 0 && selected >= 0, "input and model roles");
    expect([&] { return ready() && model->rowCount() == 3; }, "initial listing");
    QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
    expect(
        [&] {
            return ready() && rowAt(pane("listViewport"), 2) &&
                   model->index(0, 0).data(uri).toString() == url("a") &&
                   model->index(1, 0).data(uri).toString() == pair.first() &&
                   model->index(2, 0).data(uri).toString() == pair.last();
        },
        "ordered list");
    if (keys) {
        QTest::keyClick(w, Qt::Key_End);
        expect([&] { return selection() == QStringList{pair.last()}; }, "End selects only z");
        auto *other = rowAt(pane("listViewport"), 1);
        QTest::mouseMove(w, center(other));
        expect([&] { return other->isUnderMouse() && selection() == QStringList{pair.last()}; },
               "pointer over unrelated b");
        auto *preview = w->findChild<QObject *>("quickView");
        QTest::keyClick(w, Qt::Key_Space);
        expect([&] {
            auto *body = w->findChild<QQuickItem *>("quickViewText");
            return preview && preview->property("opened").toBool() &&
                   preview->property("entryUri").toString() == pair.last() && body &&
                   body->isVisible() && body->property("text").toString() == "paired preview";
        }, "list preview z not b");
        QTest::keyClick(w, Qt::Key_Space);
        expect([&] { return ready() && !preview->property("visible").toBool(); },
               "Space still closes unfocused preview controls");
        QTest::keyClick(w, Qt::Key_Space);
        expect([&] { return preview->property("opened").toBool(); }, "preview reopened");
        auto *slide = w->findChild<QQuickItem *>("quickSlide");
        check(slide && slide->isVisible() && slide->isEnabled(), "slideshow available");
        for (int i = 0; i < 32 && !slide->hasActiveFocus(); ++i)
            QTest::keyClick(w, Qt::Key_Tab);
        check(slide->hasActiveFocus(), "Tab to slideshow");
        for (bool playing : {true, false}) {
            QTest::keyClick(w, Qt::Key_Space);
            if (!preview->property("visible").toBool() || !slide->hasActiveFocus())
                qWarning() << "slideshow lost focus" << preview->property("visible")
                           << slide->property("pressed") << preview->property("playing")
                           << w->activeFocusItem();
            expect([&] {
                return preview->property("opened").toBool() && slide->hasActiveFocus() &&
                       preview->property("playing").toBool() == playing &&
                       preview->property("entryUri").toString() == pair.last();
            }, playing ? "start slideshow" : "stop slideshow");
        }
        QTest::keyClick(w, Qt::Key_Escape);
        expect([&] { return ready() && !preview->property("visible").toBool() &&
                            other->isUnderMouse(); }, "preview returns to hovered list");
        auto *properties = w->findChild<QObject *>("propertiesDialog");
        auto *metadata = w->findChild<QObject *>("propertiesModel");
        QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
        expect([&] {
            return properties && metadata && properties->property("opened").toBool() &&
                   metadata->property("requestedUri").toString() == pair.last();
        }, "properties target z not b");
        QTest::keyClick(w, Qt::Key_Escape);
        expect([&] { return ready() && !properties->property("visible").toBool(); },
               "properties focus return");
        check(other->isUnderMouse(), "b remains under pointer");
        auto *activation = w->findChild<QObject *>("fileActivation");
        QTest::keyClick(w, Qt::Key_O, Qt::ControlModifier | Qt::ShiftModifier);
        auto *otherHandler = w->findChild<QQuickItem *>("otherHandler");
        expect([&] { return otherHandler && otherHandler->hasActiveFocus(); }, "other application");
        QTest::keyClick(w, Qt::Key_Space);
        expect([&] {
            return activation && portal.calls == 1 && !activation->property("portalBusy").toBool() &&
                   ready() && selection() == QStringList{pair.last()};
        }, "OpenFile z with ask and focus return");
        fprintf(stderr, "PASS hovered b preview properties and portal descriptor z\n");
        QTest::keyClick(w, Qt::Key_Up, Qt::ShiftModifier);
    } else {
        auto *list = pane("listViewport");
        auto *last = rowAt(list, 2);
        const auto start = last->mapToScene(QPointF(40, last->height() + 55)).toPoint();
        check(list->contains(list->mapFromScene(start)), "background below last row");
        const auto tip = last->mapToScene(QPointF(120, last->height() / 2)).toPoint();
        auto *second = rowAt(list, 1);
        check(second, "second list row");
        const auto end = second->mapToScene(QPointF(120, second->height() / 2)).toPoint();
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
        QTest::mouseMove(w, (start + tip) / 2);
        QTest::mouseMove(w, tip);
        expect(
            [&] {
                return pane("rubberBand") && pane("rubberBand")->isVisible() &&
                       selection() == QStringList{pair.last()};
            },
            "live band on z only");
        // No move to b. The release sample must add it.
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, end);
    }
    expect(
        [&] {
            return ready() && !view->property("bandActive").toBool() && selection() == pair &&
                   view->property("selectionCount").toInt() == 2;
        },
        "exact range");
    fprintf(stderr, "RESULT selection %s\n", qPrintable(selection().join("|")));

    QTest::keyClick(w, Qt::Key_4, Qt::ControlModifier);
    auto tree = [&] { return pane("treeViewport"); };
    auto current = [&] { return view->property("treeCurrentUri").toString(); };
    expect([&] { return ready() && rowAt(tree(), 2); }, "three tree rows");
    if (keys)
        QTest::keyClick(w, Qt::Key_Home);
    else
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center(rowAt(tree(), 0)));
    expect([&] { return current() == url("a") && view->property("selectionCount").toInt() == 1; },
           "unrelated tree selection");
    if (keys) {
        QTest::keyClick(w, Qt::Key_End);
        expect([&] { return current() == pair.last(); }, "End in tree");
        QTest::keyClick(w, Qt::Key_F10, Qt::ShiftModifier);
    } else {
        QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, center(rowAt(tree(), 2)));
    }
    auto menu = [&] { return w->findChild<QObject *>("treeContextMenu"); };
    auto entry = [&](int index) {
        return menu() ? rowAt(menu()->property("contentItem").value<QQuickItem *>(), index)
                      : nullptr;
    };
    expect(
        [&] {
            return menu() && menu()->property("opened").toBool() &&
                   menu()->property("targetUri").toString() == pair.last() &&
                   menu()->property("targetName").toString() == "z.txt" &&
                   !menu()->property("targetDirectory").toBool() && current() == pair.last() &&
                   view->property("selectionCount").toInt() == 1 && rowAt(tree(), 2) &&
                   rowAt(tree(), 2)->property("selected").toBool() &&
                   rowAt(tree(), 2)->property("renameAnchorUri").toString() == pair.last() &&
                   entry(2) && entry(2)->property("actionId").toString() == "quickView";
        },
        "tree context z");
    fprintf(stderr, "RESULT context %s\n", qPrintable(current()));
    if (keys) {
        QTest::keyClick(w, Qt::Key_Escape);
        expect(
            [&] {
                return ready() && menu() && !menu()->property("visible").toBool() &&
                       current() == pair.last();
            },
            "menu Escape restores z");
        QTest::keyClick(w, Qt::Key_Space);
    } else {
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center(entry(2)));
    }
    auto *dialog = w->findChild<QObject *>("quickView");
    expect(
        [&] {
            auto *body = w->findChild<QQuickItem *>("quickViewText");
            return dialog && dialog->property("opened").toBool() &&
                   dialog->property("entryUri").toString() == pair.last() && body &&
                   body->isVisible() && body->property("text").toString() == "paired preview";
        },
        "visible preview and exact text");
    fprintf(stderr, "RESULT preview %s\n", qPrintable(dialog->property("entryUri").toString()));
    QTest::keyClick(w, Qt::Key_Escape);
    expect(
        [&] {
            return ready() && !dialog->property("visible").toBool() && current() == pair.last() &&
                   rowAt(tree(), 0);
        },
        "preview Escape restores z");
    if (keys) {
        QTest::keyClick(w, Qt::Key_Home);
        expect([&] { return current() == url("a"); }, "Home in tree");
        QTest::keyClick(w, Qt::Key_Return);
    } else {
        QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, center(rowAt(tree(), 0)));
        expect(
            [&] {
                return menu() && menu()->property("opened").toBool() &&
                       menu()->property("targetUri").toString() == url("a") &&
                       menu()->property("targetDirectory").toBool() && entry(0) &&
                       entry(0)->property("actionId").toString() == "open";
            },
            "folder menu after file");
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center(entry(0)));
    }
    expect(
        [&] {
            return ready() && model->property("location").toString() == home + "/a" &&
                   model->rowCount() == 1 &&
                   model->index(0, 0).data(uri).toString() == url("a/child.txt");
        },
        "open folder and check child");
    const auto openedChild = model->index(0, 0).data(uri).toString();
    if (keys) {
        QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
        expect([&] { return ready() && model->property("location").toString() == home &&
                            model->rowCount() == 3; }, "return from tree child");
        QTest::keyClick(w, Qt::Key_3, Qt::ControlModifier);
        auto columns = [&] { return pane("columnsView"); };
        expect([&] { return columns() && columns()->isVisible() && ready(); }, "columns");
        QTest::keyClick(w, Qt::Key_Home);
        expect([&] { return columns()->property("currentUri").toString() == url("a"); },
               "parent cursor");
        QTest::keyClick(w, Qt::Key_Right);
        const auto child = url("a/child.txt");
        expect([&] { return columns()->property("currentUri").toString() == child &&
                            columns()->property("activeLocation").toString() == url("a"); },
               "child cursor");
        QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
        auto *dialog = w->findChild<QObject *>("propertiesDialog");
        auto *details = w->findChild<QObject *>("propertiesModel");
        expect([&] { return dialog && details && dialog->property("opened").toBool() &&
                            details->property("requestedUri").toString() == child; },
               "properties from child column");
        QTest::keyClick(w, Qt::Key_Escape);
        expect([&] { return ready() && !dialog->property("visible").toBool() &&
                            columns()->property("currentUri").toString() == child; },
               "return to child cursor");
        fprintf(stderr, "PASS child column properties and return\n");
    }
    fprintf(stderr, "RESULT child %s\nPASS fileview-pairs %s\n",
            qPrintable(openedChild), qPrintable(input));
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *model = w->findChild<QAbstractItemModel *>("folderModel");
            auto *view = w->findChild<QQuickItem *>("folderView");
            if (!model || !view || !model->rowCount())
                continue;
            timer->stop();
            run(w, model, view);
            return;
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
