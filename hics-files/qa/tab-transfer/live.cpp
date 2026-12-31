#include <QClipboard>
#include <QFile>
#include <QJSValue>
#include <QMimeData>
#include <cstdio>
#include <cstdlib>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSaveFile>
#include <QTest>
#include <QTimer>
#include <QUrl>

static QString path(const char *file) {
    return qEnvironmentVariable("HICS_HANDOFF") + "/" + file;
}

static void publish(const char *file, QByteArray data = "ok") {
    QSaveFile out(path(file));
    if (!out.open(QIODevice::WriteOnly) || out.write(data) != data.size() || !out.commit())
        qFatal("cannot publish probe state");
}

static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = findItem(child, name)) return found;
    return nullptr;
}

// Observation only. Input, clipboard routing and focus changes belong to the
// private Wayland seat. No path, token or command is injected into the client.
static void observeKeys(QQuickWindow *w, QObject *model, bool source, QTimer *timer) {
    static QStringList initial;
    static QStringList pair;
    static bool offered = false;
    static QString receivedType;
    auto fail = [](const char *why) {
        fprintf(stderr, "FAIL tab keys %s: %s\n", qgetenv("HICS_ROLE").constData(), why);
        std::exit(1);
    };
    const auto tabs = w->property("tabLocations").value<QJSValue>().toVariant().toStringList();
    const auto active = w->property("activeTab").toInt();
    const bool ready = w->property("canReceiveTab").toBool();
    auto location = model->property("location").toString();
    if (location.startsWith("file:")) location = QUrl(location).toLocalFile();
    if (initial.isEmpty()) {
        if (!ready || !w->isActive() || tabs.size() != 1 || active != 0 ||
            location != qEnvironmentVariable("HOME")) return;
        initial = tabs;
        publish(source ? "sender" : "receiver");
        return;
    }
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *palette = w->findChild<QObject *>("commandPalette");
    if (!query || !palette) fail("missing palette");
    if (query->hasActiveFocus()) {
        const auto text = query->property("text").toString();
        const auto code = palette->property("selectedCode").toString();
        const bool replay = !source && !pair.isEmpty();
        if (replay) {
            const auto *mime = QGuiApplication::clipboard()->mimeData();
            if (!mime || !mime->formats().contains(receivedType)) fail("offer lost before replay");
        }
        if (text.isEmpty())
            publish(source ? "copy-query" : replay ? "replay-query" : "paste-query");
        else if (text == (source ? "copytab" : "pastetab") && code == (source ? "copyTab" : "pasteTab"))
            publish(source ? "copy-selected" : replay ? "replay-selected" : "paste-selected");
        return;
    }
    if (!ready) return;
    if (!offered && !source) {
        if (!w->isActive() || !QFile::exists(path("copied"))) return;
        const auto *mime = QGuiApplication::clipboard()->mimeData();
        if (!mime) return;
        for (const auto &type : mime->formats()) {
            if (!type.startsWith("application/x-hics-tab-v1-")) continue;
            receivedType = type;
            publish("offered", type.toLatin1());
            offered = true;
            break;
        }
        return;
    }
    if (pair.isEmpty()) {
        if (tabs.size() != 2 || active != 1 || location != path("source/home")) return;
        if (tabs.first() != initial.first()) fail("original tab changed");
        if (tabs.last() != location && QUrl(tabs.last()).toLocalFile() != location)
            fail("wrong URI in new tab");
        pair = tabs;
        publish(source ? "second" : "opened");
        return;
    }
    if (tabs != pair || active != 1 || location != path("source/home"))
        fail("tab closed, moved or duplicated on replay");
    auto *notice = w->findChild<QQuickItem *>("tabDragExplanation");
    if (source && !offered) {
        if (!notice || !notice->isVisible() || !notice->property("text").toString().startsWith("Tab copied.")) return;
        const auto *mime = QGuiApplication::clipboard()->mimeData();
        if (!mime || mime->formats().size() != 1 ||
            !mime->formats().first().startsWith("application/x-hics-tab-v1-"))
            fail("expected one opaque clipboard offer");
        publish("copied", mime->formats().first().toLatin1());
        offered = true;
        return;
    }
    if (source) {
        if (!QFile::exists(path("accepted"))) return;
    } else if (!notice || !notice->isVisible() ||
               !notice->property("text").toString().startsWith("Tab unavailable.")) return;
    timer->stop();
    if (!w->grabWindow().save(path(source ? "origin.png" : "transfer.png"))) fail("screenshot");
    publish(source ? "retained" : "accepted");
    qApp->quit();
}

static void observe() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static bool ready = false;
        const bool source = qgetenv("HICS_ROLE") == "source";
        for (auto *surface : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(surface);
            if (!w || !w->isExposed()) continue;
            auto *model = w->findChild<QObject *>("folderModel");
            if (!model || model->property("totalCount").toInt() < 1) continue;
            if (qgetenv("HICS_TAB_KEYS") == "1") {
                observeKeys(w, model, source, timer);
                return;
            }
            if (!w->property("canReceiveTab").toBool()) continue;
            auto location = model->property("location").toString();
            if (location.startsWith("file:")) location = QUrl(location).toLocalFile();
            auto *bar = findItem(w->contentItem(), "locationTabBar");
            const int count = bar ? bar->property("count").toInt() : 1;
            if (!ready) {
                if (count != 1 || location != qEnvironmentVariable("HOME")) continue;
                ready = true;
                if (source) QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
                else publish("receiver");
                return;
            }
            if (qgetenv("HICS_TAB_LOSS") == "1") {
                if (!source && QFile::exists(path("close-receiver"))) {
                    if (count != 1 || location != qEnvironmentVariable("HOME"))
                        qFatal("receiver changed before release");
                    timer->stop();
                    qApp->quit();
                    return;
                }
                if (source && QFile::exists(path("released"))) {
                    if (count != 2 || w->property("activeTab").toInt() != 1 ||
                        location != path("source/home"))
                        qFatal("origin changed after receiver exit");
                    if (bar->property("dropIndex").toInt() != -1) return;
                    for (auto *other : QGuiApplication::allWindows())
                        if (other != w && other->isVisible()) return;
                    if (!w->grabWindow().save(path("origin.png"))) qFatal("missing origin");
                    publish("retained");
                    timer->stop();
                    qApp->quit();
                    return;
                }
            }
            if (count != 2 || w->property("activeTab").toInt() != 1 ||
                location != path("source/home")) continue;
            if (source && !QFile::exists(path("accepted"))) {
                auto *tab = findItem(w->contentItem(), "locationTab1");
                if (!tab || tab->width() <= 0) continue;
                const auto p = tab->mapToScene(tab->boundingRect().center()).toPoint();
                publish("position", QByteArray::number(p.x()) + " " + QByteArray::number(p.y()));
                return;
            }
            timer->stop();
            if (!w->grabWindow().save(path(source ? "origin.png" : "transfer.png")))
                qFatal("missing screenshot");
            publish(source ? "retained" : "accepted");
            qApp->quit();
            return;
        }
    });
    timer->start(150);
}
Q_COREAPP_STARTUP_FUNCTION(observe)
