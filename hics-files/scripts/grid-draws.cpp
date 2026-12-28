// Test-only preload for test-grid-draws.py, paired with qa/atlas/count.cpp.
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QTimer>
#include <QUrl>

extern "C" void atlasStart(QQuickWindow *);
extern "C" int atlasFinish();

namespace {
void collect(QQuickItem *item, const QString &name, QList<QQuickItem *> &out) {
    if (!item->isVisible() || item->opacity() != 1) return;
    if (item->objectName() == name) out.append(item);
    for (auto *child : item->childItems()) collect(child, name, out);
}

int verify(QQuickItem *grid, const QImage &shot) {
    QList<QQuickItem *> images;
    collect(grid, "gridCachedThumbnail", images);
    QSet<QString> names;
    QSet<QPoint> centers;
    const auto area = grid->mapRectToScene(grid->boundingRect());
    for (auto *image : images) {
        if (!image->property("ready").toBool() || !image->property("atlasSupported").toBool()
            || image->property("atlasSlot").toInt() < 0
            || !area.contains(image->mapRectToScene(image->boundingRect()))) continue;
        const auto name = image->property("entryId").toUrl().fileName();
        bool ok = false;
        int n = name.left(3).toInt(&ok);
        if (!ok || n < 0 || n >= 256 || name != QString("%1.png").arg(n, 3, 10, QChar('0'))) continue;
        const auto displayName = QChar(0x2068) + name + QChar(0x2069);
        auto *row = image->parentItem();
        while (row && row != grid && row->property("name").toString() != displayName)
            row = row->parentItem();
        if (!row || row == grid) continue;
        QList<QQuickItem *> labels;
        collect(row, "cutVisualName", labels);
        bool caption = false;
        for (auto *label : labels)
            if (label->property("plainCaption").toString() == displayName && !label->boundingRect().isEmpty()
                && area.contains(label->mapRectToScene(label->boundingRect()))) caption = true;
        if (!caption) continue;
        const auto p = (image->mapToScene(image->boundingRect().center()) * shot.devicePixelRatio()).toPoint();
        if (!shot.valid(p) || centers.contains(p)) continue;
        const auto color = shot.pixelColor(p);
        if (color.alpha() != 255 || qAbs(color.red() - (n % 8) * 32) > 1
            || qAbs(color.green() - ((n / 8) % 8) * 32) > 1
            || qAbs(color.blue() - (n / 64) * 64 - 32) > 1) continue;
        names.insert(name);
        centers.insert(p);
    }
    return names.size();
}

void start() {
    if (qgetenv("HICS_GRID_DRAWS") != "1") return;
    qunsetenv("LD_PRELOAD");
    qunsetenv("HICS_GRID_DRAWS");
    auto *timer = new QTimer(QCoreApplication::instance());
    QObject::connect(timer, &QTimer::timeout, timer, [timer, sent = false]() mutable {
        for (auto *top : QGuiApplication::topLevelWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(top);
            if (!window || !window->isVisible()) continue;
            window->resize(3840, 2160);
            auto *dialog = window->findChild<QObject *>("telemetryDialog");
            const bool modal = dialog && dialog->property("visible").toBool();
            if (modal || !sent) {
                for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                    QKeyEvent key(type, modal ? Qt::Key_Escape : Qt::Key_1,
                                  modal ? Qt::NoModifier : Qt::ControlModifier);
                    QCoreApplication::sendEvent(window, &key);
                }
                sent = !modal;
                return;
            }
            auto *root = window->contentItem();
            QList<QQuickItem *> grids;
            collect(root, "gridViewport", grids);
            if (grids.size() != 1) continue;
            auto *grid = grids.first();
            if (!grid->clip() || grid->property("count").toInt() != 256) continue;
            const auto area = grid->mapRectToScene(grid->boundingRect());
            if (!root->boundingRect().contains(area)) continue;
            const auto full = window->grabWindow();
            const int count = verify(grid, full);
            qInfo("FULL verified=%d", count);
            if (count < 100) continue;
            const auto directory = qEnvironmentVariable("TMPDIR") + "/";
            if (!full.save(directory + "full.png")) qFatal("full capture failed");
            timer->stop();
            auto *host = new QQuickItem(root);
            host->setPosition(area.topLeft());
            host->setSize(area.size());
            grid->setParentItem(host);
            for (auto *child : root->childItems())
                if (child != host) child->setOpacity(0);
            auto check = [=](const QString &file) {
                const auto shot = window->grabWindow();
                for (auto *child : root->childItems())
                    if (child != host && child->isVisible() && child->opacity() > 0)
                        qFatal("other content visible");
                const int verified = verify(grid, shot);
                if (verified < 100 || grid->parentItem() != host
                    || grid->mapRectToScene(grid->boundingRect()) != area || !shot.save(directory + file))
                    qFatal("grid verification failed: %d", verified);
                qInfo("GRID verified=%d", verified);
            };
            QTimer::singleShot(0, grid, [=] {
                check("before.png");
                atlasStart(window);
                QObject::connect(window, &QQuickWindow::frameSwapped, grid,
                    [window, check, remaining = 10]() mutable {
                        if (remaining <= 0) return;
                        if (--remaining) { window->update(); return; }
                        const int peak = atlasFinish();
                        check("after.png");
                        qInfo("GRID peak=%d", peak);
                        QCoreApplication::exit(peak > 0 ? 0 : 74);
                    }, Qt::QueuedConnection);
                window->update();
            });
            return;
        }
    });
    timer->start(300);
    QTimer::singleShot(45000, timer, [] { QCoreApplication::exit(73); });
}
}
Q_COREAPP_STARTUP_FUNCTION(start)
