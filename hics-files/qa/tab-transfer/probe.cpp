#include <QDrag>
#include <QFile>
#include <QGuiApplication>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QMimeData>
#include <QQuickWindow>
#include <QQuickItem>
#include <QSaveFile>
#include <QTest>
#include <QTimer>
#include <QUrl>

static QString path(const char *name) {
    return QString::fromUtf8(qgetenv("HICS_HANDOFF")) + "/" + name;
}
[[noreturn]] static void fail(const char *reason) {
    std::fprintf(stderr, "FAIL tab drag %s: %s\n", qgetenv("HICS_ROLE").constData(), reason);
    std::exit(1);
}
static void publish(const char *name, const QByteArray &value) {
    QSaveFile file(path(name));
    if (!file.open(QIODevice::WriteOnly) || file.write(value) != value.size() || !file.commit())
        fail("could not write fixture");
}
static int offered = 0;
Qt::DropAction QDrag::exec(Qt::DropActions actions, Qt::DropAction preferred) {
    auto types = mimeData()->formats();
    const auto uri = QUrl::fromLocalFile(path("source/home")).toEncoded();
    if (++offered != 1 || actions != Qt::CopyAction || preferred != Qt::CopyAction ||
        types.size() != 1 || !types.first().startsWith("application/x-hics-tab-v1-") ||
        mimeData()->data(types.first()) != uri + "\r\n")
        fail("wrong tab URI offer");
    publish(qgetenv("HICS_ROLE") == "source" ? "offer" : "return-offer", types.first().toLatin1());
    return Qt::CopyAction;
}
static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *item = visible(child, name)) return item;
    return nullptr;
}
static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static int step = 0, ticks = 0;
        if (++ticks > 120) {
            std::fprintf(stderr, "step=%d offers=%d\n", step, offered);
            fail("timeout");
        }
        for (auto *surface : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(surface);
            if (!w || !w->isVisible()) continue;
            auto *model = w->findChild<QObject *>("folderModel");
            if (!model || !w->property("canReceiveTab").toBool() ||
                model->property("totalCount").toInt() < 1) continue;
            auto *bar = visible(w->contentItem(), "locationTabBar");
            const auto count = bar ? bar->property("count").toInt() : 1;
            auto drag = [&] {
                auto *item = visible(w->contentItem(), "locationTab1");
                if (!item || !item->isVisible()) return false;
                auto at = item->mapToScene(item->boundingRect().center()).toPoint();
                QTest::mouseMove(w, at);
                QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, at);
                QTest::mouseMove(w, at + QPoint(0, 30));
                QTest::mouseMove(w, at + QPoint(0, 170));
                QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, at + QPoint(0, 170));
                return true;
            };
            auto receive = [&](const char *name) {
                QFile offer(path(name));
                if (!offer.open(QIODevice::ReadOnly)) return false;
                QMimeData mime;
                mime.setData(QString::fromLatin1(offer.readAll()), "untrusted");
                const QPointF pos(w->width()/2, w->height()/2);
                // A stale tab marker must not fall through to a file-copy handler.
                QMimeData broken;
                broken.setUrls({QUrl::fromLocalFile(path("source/home/marker #1"))});
                broken.setData("application/x-hics-tab-v1-not-a-token", "invalid");
                QDragEnterEvent rejected(pos, Qt::CopyAction, &broken, Qt::LeftButton, Qt::NoModifier);
                QCoreApplication::sendEvent(w, &rejected);
                if (rejected.isAccepted()) fail("invalid marker was accepted");
                QDragEnterEvent enter(pos, Qt::CopyAction, &mime, Qt::LeftButton, Qt::NoModifier);
                QCoreApplication::sendEvent(w, &enter);
                if (!enter.isAccepted()) fail("enter rejected");
                QDropEvent drop(pos, Qt::CopyAction, &mime, Qt::LeftButton, Qt::NoModifier);
                QCoreApplication::sendEvent(w, &drop);
                if (!drop.isAccepted()) fail("drop rejected");
                return true;
            };
            if (qgetenv("HICS_ROLE") == "source") {
                if (step == 0) {
                    if (!QFile::exists(path("ready"))) return;
                    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
                } else if (step == 1) {
                    if (!drag()) return;
                } else if (step == 2) {
                    if (!QFile::exists(path("accepted"))) return;
                    if (count != 2 || offered != 1 || w->property("activeTab").toInt() != 1)
                        fail("source tab was moved or closed");
                    if (!receive("return-offer")) return;
                } else if (step == 3) {
                    if (count != 3 || w->property("activeTab").toInt() != 2) return;
                    publish("returned", "ok");
                } else {
                    if (!QFile::exists(path("receiver-exited"))) return;
                    auto *marker = visible(w->contentItem(), "tabMotionMarker");
                    if (!marker || bar->property("dropIndex").toInt() != -1 ||
                        count != 3 || w->property("activeTab").toInt() != 2)
                        fail("source lost the returned tab or kept drag feedback");
                    if (!w->grabWindow().save(path("returned.png"))) fail("missing return frame");
                    timer->stop();
                    qApp->quit();
                }
            } else if (step == 0) {
                publish("ready", "ok");
            } else if (step == 1) {
                if (!receive("offer")) return;
            } else if (step == 2) {
                if (w->property("activeTab").toInt() != 1) return;
                auto location = model->property("location").toString();
                if (location.startsWith("file:")) location = QUrl(location).toLocalFile();
                if (count != 2 || location != path("source/home")) fail("wrong target");
                if (!w->grabWindow().save(path("transfer.png"))) fail("missing screenshot");
                if (!drag()) return;
                publish("accepted", "ok");
            } else {
                if (!QFile::exists(path("returned"))) return;
                if (offered != 1 || count != 2) fail("return changed sender");
                timer->stop();
                qApp->quit();
            }
            ++step;
            return;
        }
    });
    timer->start(160);
}
Q_COREAPP_STARTUP_FUNCTION(run)
