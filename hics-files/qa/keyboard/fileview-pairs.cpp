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

static QQuickItem *rowAt(QQuickItem *pane, int index) {
    QQuickItem *row = nullptr;
    if (!pane || !QMetaObject::invokeMethod(pane, "itemAtIndex", qReturnArg(row),
                                            Q_ARG(int, index)))
        return nullptr;
    return row && row->isVisible() && row->height() > 0 ? row : nullptr;
}

static void run(QQuickWindow *w, QAbstractItemModel *model, QQuickItem *view) {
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
    fprintf(stderr, "RESULT child %s\nPASS fileview-pairs %s\n",
            qPrintable(model->index(0, 0).data(uri).toString()), qPrintable(input));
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
