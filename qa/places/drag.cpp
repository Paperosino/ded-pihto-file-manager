#include <QDir>
#include <QDrag>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void fail(const char *why) {
    std::fprintf(stderr, "FAIL Places source: %s\n", why);
    std::exit(5);
}
static QUrl expected;
static int offers;
// The pointer travels through the real Qt handlers. Inspect the outbound
// native offer before a platform takes ownership, then simulate cancellation.
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction preferred) {
    if (!expected.isValid() || actions != Qt::CopyAction || preferred != Qt::CopyAction ||
        !mimeData() || !mimeData()->hasFormat("text/uri-list") ||
        mimeData()->urls() != QList<QUrl>{expected})
        fail("wrong URI, source or transfer action");
    ++offers;
    return Qt::IgnoreAction;
}
static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = findItem(child, name)) return found;
    return nullptr;
}
static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static QPoint start, finish;
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            if (step == 0) { w->resize(1200, 1280); ++step; return; }
            auto *model = w->findChild<QObject *>("folderModel");
            auto *side = findItem(w->contentItem(), "widePlacesSidebar");
            auto *places = w->findChild<QObject *>("placesModel");
            if (!places || places->property("busy").toBool()) continue;
            if (!model || !side || model->property("busy").toBool()) continue;
            if (model->property("location").toString() != QDir::homePath())
                fail("drag navigated");
            if (step == 7) {
                if (offers != 2 || side->property("reorderActive").toBool())
                    fail("unexpected drag count or lingering reorder");
                puts("PASS Places local and bookmarked source, encoded URI, copy-only and cancellation");
                QCoreApplication::quit();
                return;
            }
            const bool bookmark = step >= 4;
            auto *item = findItem(side, bookmark ? "place-XDG_DOWNLOAD_DIR" : "place-XDG_DOCUMENTS_DIR");
            if (!item) continue;
            switch ((step - 1) % 3) {
            case 0: {
                expected = QUrl::fromLocalFile(QDir::homePath() +
                                               (bookmark ? "/Downloads" : "/Docs #1"));
                const auto centre = item->mapToScene(item->boundingRect().center());
                if (!w->contentItem()->contains(centre)) fail("source outside window");
                for (auto *parent = item->parentItem(); parent; parent = parent->parentItem())
                    if (parent->clip() && !parent->contains(parent->mapFromScene(centre)))
                        fail("source clipped");
                if (start != centre.toPoint()) {
                    start = centre.toPoint();
                    w->update();
                    return;
                }
                finish = start + QPoint(int(side->width()) + 40, 0);
                QTest::mouseMove(w, start);
                QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
                if (!item->property("down").toBool()) fail("press did not reach place");
                QTest::mouseMove(w, start + QPoint(24, 0));
                break;
            }
            case 1:
                if (bookmark && (!side->property("reorderActive").toBool() || offers != 1))
                    fail("bookmark did not start as internal reorder");
                QTest::mouseMove(w, finish);
                break;
            case 2:
                QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, finish);
                if (offers != (bookmark ? 2 : 1)) fail(bookmark ? "bookmark offer count" : "XDG offer count");
                break;
            }
            ++step;
            return;
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(run)
