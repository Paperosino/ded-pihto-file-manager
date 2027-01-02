// Test-only preload for test-grid-draws.py, paired with qa/atlas/count.cpp.
#include <QGuiApplication>
#include <algorithm>
#include <QKeyEvent>
#include <QMap>
#include <QPointer>
#include <rhi/qrhi.h>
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

// Count partially visible cells as well. A fading image is deliberately
// excluded by collect(), so compare against the expected cell identities.
using Scene = QMap<QString, QPair<int, QRectF>>;

bool painted(QQuickItem *glyph, const QRectF &bounds, const QImage &shot) {
    const auto ink = glyph->property("color").value<QColor>();
    if (!ink.isValid() || ink.alpha() != 255) return false;
    const auto scale = shot.devicePixelRatio();
    const auto pixels = QRectF(bounds.topLeft() * scale, bounds.size() * scale).toAlignedRect();
    if (!shot.rect().contains(pixels)) return false;
    int foreground = 0, background = 0;
    for (int y = pixels.top(); y <= pixels.bottom(); ++y)
        for (int x = pixels.left(); x <= pixels.right(); ++x) {
            const auto c = shot.pixelColor(x, y);
            const int error = qMax(qAbs(c.red() - ink.red()),
                                   qMax(qAbs(c.green() - ink.green()), qAbs(c.blue() - ink.blue())));
            if (c.alpha() == 255 && error <= 8) ++foreground;
            if (error > 32) ++background;
        }
    return foreground >= 4 && background >= 4;
}

bool settled(QQuickItem *grid, const QRectF &area, Scene &scene, const QImage *shot) {
    QList<QQuickItem *> labels;
    collect(grid, "cutVisualName", labels);
    QSet<QString> expected, ready, fallback;
    QSet<int> slotsInUse;
    int clips = 0;
    for (auto *label : labels) {
        auto *row = label;
        while (row && row != grid && !row->property("entryUri").isValid())
            row = row->parentItem();
        if (!row || row == grid || !area.intersects(row->mapRectToScene(row->boundingRect())))
            continue;
        if (label->clip() && ++clips == 1)
            qInfo("caption %.1fx%.1f content %.1fx%.1f", label->width(), label->height(),
                  label->property("contentWidth").toDouble(), label->property("contentHeight").toDouble());
        const auto uri = row->property("entryUri").toUrl().fileName();
        expected.insert(uri);
        QList<QQuickItem *> images;
        collect(row, "gridCachedThumbnail", images);
        for (auto *image : images) {
            if (!image->property("ready").toBool() || !image->property("atlasSupported").toBool()
                || image->property("entryId").toUrl().fileName() != uri) continue;
            const int page = image->property("atlasPage").toInt();
            const int slot = image->property("atlasSlot").toInt();
            if (page < 0 || page >= 2 || slot < 0 || slot >= 64
                || slotsInUse.contains(page * 64 + slot)) qFatal("invalid or duplicate atlas slot");
            slotsInUse.insert(page * 64 + slot);
            const auto rect = image->mapRectToScene(image->boundingRect());
            if (!area.contains(rect)) return false;
            scene.insert(uri, {page * 64 + slot, rect});
            ready.insert(uri);
        }
        QList<QQuickItem *> glyphs;
        collect(row, "thumbnailFallbackGlyph", glyphs);
        if (glyphs.size() == 1 && !glyphs.first()->boundingRect().isEmpty()
            && !glyphs.first()->property("text").toString().isEmpty()) {
            auto *glyph = glyphs.first();
            const auto bounds = glyph->mapRectToScene(glyph->boundingRect());
            if (!area.contains(bounds) || (shot && !painted(glyph, bounds, *shot))) return false;
            scene.insert(uri, {-1, bounds});
            fallback.insert(uri);
        }
    }
    qInfo("VISIBLE cells=%lld ready=%lld fallback=%lld clips=%d", (long long)expected.size(),
          (long long)ready.size(), (long long)fallback.size(), clips);
    // The fixture fits 256 delegates, but §9.3 mandates just 2 x 64 slots.
    // Keep every overflow icon in the measured scene. Never accept a missing
    // image while a slot is available or count a fading texture as settled.
    return expected.size() == 256 && ready.size() == 128 && slotsInUse.size() == 128
        && fallback.size() == 128 && !ready.intersects(fallback);
}

using Rows = QList<QPair<QPointer<QQuickItem>, QString>>;

int verify(QQuickItem *grid, const QImage &shot, Rows *visible = nullptr) {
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
        if (visible) visible->append({row, name});
        names.insert(name);
        centers.insert(p);
    }
    return names.size();
}

// Require an actual live delegate to change URI, not a recycled address.
// Only rows with both a matching caption and a sampled fixture pixel count.
struct ScrollProbe {
    int step = 0;
    int reused = 0;
    int polls = 0;
    Rows history;
    void sample(QQuickWindow *window, QQuickItem *grid, const QImage &shot) {
        Rows rows;
        const int checked = verify(grid, shot, &rows);
        const bool bottom = step % 2;
        auto *view = window->findChild<QQuickItem *>("folderView");
        if (++polls % 20 == 0) {
            qInfo() << "waiting scroll" << step << "checked" << checked
                    << "index" << grid->property("currentIndex")
                    << "offset" << grid->property("contentY") << grid->property("contentHeight")
                    << "focus" << window->activeFocusItem()
                    << "first/last" << rows.value(0).second << rows.value(checked-1).second;
            shot.save(qEnvironmentVariable("TMPDIR") + "/waiting.png");
        }
        auto *model = window->findChild<QObject *>("folderModel");
        if (!view || !view->hasActiveFocus() || view->property("switching").toBool() ||
            !model || model->property("busy").toBool() || model->property("refreshing").toBool() ||
            model->property("sorting").toBool() || grid->property("moving").toBool() ||
            view->property("currentIndex").toInt() != (bottom ? 255 : 0)) return;
        const QString edge = bottom ? "255.png" : "000.png";
        if (checked < 4 || !std::any_of(rows.begin(), rows.end(), [&](const auto &row) {
                return row.second == edge;
            })) return;
        for (const auto &current : rows) {
            for (const auto &old : history) {
                if (old.first && old.first == current.first && old.second != current.second) {
                    ++reused;
                    break;
                }
            }
        }
        // The reused row can finish decoding after the edge row.
        if (step == 4 && !reused) return;
        history.append(rows);
        qInfo("SCROLL step=%d edge=%s verified=%d reused=%d",
              step, qPrintable(edge), checked, reused);
        if (++step == 5) {
            QCoreApplication::exit(0);
            return;
        }
        for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent key(type, bottom ? Qt::Key_Home : Qt::Key_End, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &key);
        }
    }
};

void start() {
    if (qgetenv("HICS_GRID_DRAWS") != "1") return;
    qunsetenv("LD_PRELOAD");
    qunsetenv("HICS_GRID_DRAWS");
    const bool scroll = qEnvironmentVariableIsSet("HICS_GRID_SCROLL");
    qunsetenv("HICS_GRID_SCROLL");
    auto *timer = new QTimer(QCoreApplication::instance());
    QObject::connect(timer, &QTimer::timeout, timer, [timer, scroll, probe = ScrollProbe{}, sent = false, reported = false]() mutable {
        for (auto *top : QGuiApplication::topLevelWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(top);
            if (!window || !window->isVisible()) continue;
            window->resize(scroll ? QSize(900, 600) : QSize(3840, 2160));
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
            if (!reported && window->rhi()) {
                const auto info = window->rhi()->driverInfo();
                qInfo("DEVICE type=%d renderer=%s", int(info.deviceType), info.deviceName.constData());
                reported = true;
            }
            if (scroll) {
                probe.sample(window, grid, full);
                return;
            }
            const int count = verify(grid, full);
            Scene reference;
            if (count != 128 || !settled(grid, area, reference, &full)) continue;
            qInfo("FULL verified=%d fallback=128", count);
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
                Scene current;
                if (verified != 128 || !settled(grid, area, current, &shot) || current != reference
                    || grid->parentItem() != host
                    || grid->mapRectToScene(grid->boundingRect()) != area || !shot.save(directory + file))
                    qFatal("grid verification failed: %d", verified);
                qInfo("GRID verified=%d fallback=128", verified);
            };
            QTimer::singleShot(0, grid, [=] {
                check("before.png");
                atlasStart(window);
                QObject::connect(window, &QQuickWindow::frameSwapped, grid,
                    [window, check, grid, area, reference, remaining = 10]() mutable {
                        if (remaining <= 0) return;
                        Scene frame;
                        if (!settled(grid, area, frame, nullptr) || frame != reference)
                            qFatal("grid changed during draw measurement");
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
