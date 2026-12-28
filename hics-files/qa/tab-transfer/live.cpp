#include <QFile>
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

static void observe() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static bool ready = false;
        const bool source = qgetenv("HICS_ROLE") == "source";
        for (auto *surface : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(surface);
            if (!w || !w->isExposed() || !w->property("canReceiveTab").toBool()) continue;
            auto *model = w->findChild<QObject *>("folderModel");
            if (!model || model->property("totalCount").toInt() < 1) continue;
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
