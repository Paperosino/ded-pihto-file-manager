#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *item = findItem(child, name)) return item;
    return nullptr;
}

static bool click(QQuickItem *item) {
    if (!item || !item->window() || !item->isEnabled()) return false;
    auto pos = item->mapToScene(item->boundingRect().center()).toPoint();
    QTest::mouseMove(item->window(), pos);
    QTest::mouseClick(item->window(), Qt::LeftButton, Qt::NoModifier, pos);
    return true;
}

static QUrl rowUri(QObject *model, int index) {
    QString uri;
    if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, index)))
        qFatal("missing rowUri");
    return QUrl(uri);
}

static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0, ticks = 0;
        const auto d = qEnvironmentVariable("D");
        const auto home = d + "/home";
        const auto first = QUrl::fromLocalFile(d + "/scope/needle A.txt");
        const auto last = QUrl::fromLocalFile(d + "/scope/nested/needle Z#1.txt");
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto *m = w->findChild<QObject *>("folderModel");
            if (!m) continue;
            auto *root = w->contentItem();
            const auto location = m->property("location").toString();
            const int count = m->property("count").toInt();
            if (++ticks >= 180) {
                w->grabWindow().save(d + "/failure.png");
                std::fprintf(stderr, "smart folder step %d location=%s count=%d\n",
                             step, qPrintable(location), count);
                std::exit(42);
            }
            if (m->property("busy").toBool() || m->property("sorting").toBool() ||
                m->property("refreshing").toBool() || m->property("projecting").toBool()) return;
            if (step == 0) {
                w->resize(1200, 1000);
                ++step;
                return;
            }
            if (step == 1) {
                static bool filtered = false;
                if (!filtered && location == home && count == 1 &&
                    click(findItem(root, "placesSearch"))) {
                    filtered = true;
                    for (int key : {Qt::Key_S, Qt::Key_M, Qt::Key_A, Qt::Key_R, Qt::Key_T})
                        QTest::keyClick(w, static_cast<Qt::Key>(key));
                    return;
                }
                if (filtered && click(findItem(root, "place-saved:fixture")))
                    ++step;
                return;
            }
            if (step == 2 || step == 3) {
                if (location != "search:///.hics-saved/66697874757265" || count != 2) return;
                auto *list = findItem(root, "listViewport");
                if (!list || findItem(root, "searchResult-0")) return;
                if (step == 2) {
                    static bool setName = false;
                    if (!setName && m->property("sortField").toInt() != 0) {
                        setName = click(findItem(root, "headerName"));
                        return;
                    }
                    if (m->property("sortField").toInt() == 0 &&
                        !m->property("sortDescending").toBool() &&
                        rowUri(m, 0) == first && rowUri(m, 1) == last &&
                        click(findItem(root, "headerName"))) ++step;
                    return;
                }
                if (!m->property("sortDescending").toBool()) return;
                if (rowUri(m, 0) != last || rowUri(m, 1) != first) return;
                QQuickItem *hit = nullptr;
                if (!QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, hit),
                                               Q_ARG(int, 0)) || !hit) return;
                if (!w->grabWindow().save(d + "/sorted.png")) std::exit(43);
                if (click(hit)) ++step;
                return;
            }
            if (step == 4) {
                if (m->property("selectedCount").toInt() != 1) return;
                ++step;
                QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
                return;
            }
            if (step == 5) {
                const auto *offer = QGuiApplication::clipboard()->mimeData();
                if (!offer || !offer->hasUrls()) return;
                if (offer->urls() != QList<QUrl>{last} ||
                    offer->data("application/x-kde-cutselection") != "0") std::exit(44);
                if (click(findItem(root, "propertiesButton"))) ++step;
                return;
            }
            auto *name = findItem(root, "propertiesDisplayName");
            if (!name || name->property("text").toString() != "needle Z#1.txt") return;
            if (!w->grabWindow().save(d + "/properties.png")) std::exit(45);
            QCoreApplication::quit();
            return;
        }
    });
    timer->start(160);
}
Q_COREAPP_STARTUP_FUNCTION(run)
