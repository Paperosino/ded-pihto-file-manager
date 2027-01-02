// Count only the thumbnail layer, then verify every rendered cell against its fixture.
#include "thumbnail_item.h"
#include "preview_texture.h"
#include <QBuffer>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItemGrabResult>
#include <QTimer>
#include <array>
#include <dlfcn.h>
#include <set>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    auto start = reinterpret_cast<void (*)(QQuickWindow *)>(dlsym(RTLD_DEFAULT, "atlasStart"));
    auto finish = reinterpret_cast<int (*)()>(dlsym(RTLD_DEFAULT, "atlasFinish"));
    if (!start || !finish) return 2;
    QQuickWindow window;
    window.resize(400, 520);
    window.setColor(Qt::black);
    constexpr int capacity = 128;
    std::array<hics::ThumbnailItem *, capacity + 1> items{};
    std::array<QColor, capacity + 1> colors{};
    std::array<quint64, capacity + 1> tickets{};
    const auto bind = [&](int i, int generation) {
        colors[i] = QColor(20 + (i % 10) * 22, 20 + (i / 10) * 18, 45 + generation * 80);
        QImage tile(32, 32, QImage::Format_RGBA8888);
        tile.fill(colors[i]);
        QBuffer bytes;
        if (!bytes.open(QIODevice::WriteOnly) || !tile.save(&bytes, "PNG")) qFatal("PNG");
        const auto id = hics::publish_preview(QStringLiteral("data:image/png;base64,")
                                              + QString::fromLatin1(bytes.data().toBase64()));
        if (!id) qFatal("ticket");
        items[i]->setEntryId(QString::number(generation * (capacity + 1) + i + 1));
        items[i]->setTextureKey(QUrl(QStringLiteral("image://hics/") + QString::number(id)));
        if (tickets[i]) hics::release_preview(tickets[i]);
        tickets[i] = id;
    };
    const auto add = [&](int i) {
        auto *item = items[i] = new hics::ThumbnailItem(window.contentItem());
        item->setSize({32,32});
        item->setPosition({qreal(40*(i%10)),qreal(40*(i/10))});
        item->setThumbClass(qRound(32 * window.devicePixelRatio()));
        bind(i, 0);
    };
    int count = 100;
    for (int i = 0; i < count; ++i) add(i);
    using Cell = std::pair<int, int>;
    std::array<Cell, capacity + 1> assigned{};
    int waiting = -1, released = -1;
    QSharedPointer<QQuickItemGrabResult> pending;
    std::set<int> retired;
    int peak = -1;
    int stage = 0;
    QObject::connect(&window, &QQuickWindow::frameSwapped, &app, [&] {
        if (stage < 0) return;
        std::set<Cell> cells;
        for (int i = 0; i < count; ++i) {
            auto *item = items[i];
            if (i == released || i == waiting || (stage == 21 && retired.count(i))) {
                if (item->ready() || item->atlasPage() != -1 || item->atlasSlot() != -1)
                    qFatal("unexpected allocation for item %d at stage %d", i, stage);
                continue;
            }
            if (!item->ready()) { window.update(); return; }
            const int page = item->atlasPage(), slot = item->atlasSlot();
            if (page < 0 || page > 1 || slot < 0 || slot >= 64 ||
                !cells.emplace(page, slot).second) qFatal("invalid or duplicate slot");
            if (stage == 10) assigned[i] = {page, slot};
            if (stage == 22 && retired.count(i)) {
                if (page != 0) qFatal("rebound cell escaped the freed page");
            } else if (stage > 10 && assigned[i] != Cell{page, slot})
                qFatal("unexpected slot change for item %d at stage %d", i, stage);
        }
        if (stage == 0) start(&window);
        // Keep the grab's offscreen pass out of the QRhi draw count.
        if (stage == 4 && !pending) {
            peak = finish();
            if (peak <= 0 || peak > 4) { stage = -1; app.exit(3); return; }
        }
        if (stage == 4 || stage == 9 || stage == 10 || stage == 14 ||
            stage == 15 || stage == 19 || stage >= 20) {
            // The offscreen GLX window surface can be clipped to the logical
            // size at fractional DPR. Read the full scene into its own target.
            if (!pending) {
                pending = window.contentItem()->grabToImage();
                if (!pending) qFatal("missing scene grab");
                QObject::connect(pending.data(), &QQuickItemGrabResult::ready, &window,
                                 [&window] { window.update(); });
                return;
            }
            const auto shot = pending->image();
            if (shot.isNull()) return;
            pending.reset();
            if (shot.size() != window.size() * window.devicePixelRatio() ||
                !qFuzzyCompare(shot.devicePixelRatio(), window.devicePixelRatio()))
                qFatal("unexpected frame %dx%d DPR %.2f (window %.2f)", shot.width(),
                       shot.height(), shot.devicePixelRatio(), window.devicePixelRatio());
            for (int i = 0; i < count; ++i) {
                const auto got = shot.pixelColor((items[i]->position() + QPointF(16,16)).toPoint()
                                                 * shot.devicePixelRatio());
                const auto expected = i == released || i == waiting || (stage == 21 && retired.count(i))
                    ? QColor(Qt::black) : colors[i];
                if (got.rgb() != expected.rgb()) shot.save(qEnvironmentVariable("TMPDIR") + "/failure.png");
                if (got.rgb() != expected.rgb())
                    qFatal("frame %d item %d expected %x got %x", stage, i, expected.rgb(), got.rgb());
            }
            if (stage == 4) {
                for (int i = 0; i < count; i += 5) bind(i, 1);
            } else if (stage == 9) {
                qInfo("100 thumbnail nodes: two pixel checks, peak %d", peak);
                while (count < capacity) add(count++);
            } else if (stage == 10) {
                waiting = count;
                add(count++);
            } else if (stage == 14 || stage == 19) {
                // A full atlas keeps live pictures. Releasing one ticket must
                // wake the waiting node without touching its properties.
                const int page = stage == 14 ? 0 : 1;
                for (int i = 0; i < count; ++i) {
                    if (i != waiting && assigned[i].first == page) {
                        released = i;
                        break;
                    }
                }
                if (released < 0) qFatal("missing page %d", page);
                assigned[waiting] = assigned[released];
                waiting = -1;
                items[released]->setTextureKey(QUrl());
                hics::release_preview(tickets[released]);
                tickets[released] = 0;
            } else if (stage == 15) {
                waiting = released;
                released = -1;
                bind(waiting, 2);
            } else if (stage == 20) {
                for (int i = 0; i < count; ++i) {
                    if (i == released || assigned[i].first != 0) continue;
                    retired.insert(i);
                    items[i]->setTextureKey(QUrl());
                    hics::release_preview(tickets[i]);
                    tickets[i] = 0;
                }
                if (retired.size() != 64) qFatal("expected one complete page");
            } else if (stage == 21) {
                for (int i : retired) bind(i, 2);
            } else {
                stage = -1;
                qInfo("64 cells released and rebound while second page stayed intact");
                qInfo("128 slots: overflow waited and reused a released slot on each page");
                // Destroy live delegates while the window is still attached, as in a fast scroll.
                for (auto *item : items) delete item;
                app.exit(0);
                return;
            }
        }
        ++stage;
        window.update();
    }, Qt::QueuedConnection);
    QTimer::singleShot(15000, &app, [&] { app.exit(4); });
    window.show();
    const int result = app.exec();
    for (auto ticket : tickets) if (ticket) hics::release_preview(ticket);
    return result;
}
