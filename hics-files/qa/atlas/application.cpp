// Test-only preload. Launch the normal application, observing actual delegates and pixels.
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

extern "C" void atlasStart(QQuickWindow *);
extern "C" int atlasFinish();

namespace {
void collect(QQuickItem *item, const QString &name, QList<QQuickItem *> &out) {
    if (!item->isVisible()) return;
    if (item->objectName() == name && item->property("ready").toBool()
        && item->property("atlasSupported").toBool() && item->property("atlasSlot").toInt() >= 0
        && item->opacity() == 1)
        out.append(item);
    for (auto *child : item->childItems()) collect(child, name, out);
}

void start() {
    if (qgetenv("HICS_ATLAS_PROBE") != "1") return;
    qunsetenv("LD_PRELOAD");
    qunsetenv("HICS_ATLAS_PROBE");
    auto *timer = new QTimer(QCoreApplication::instance());
    QObject::connect(timer, &QTimer::timeout, timer, [timer, stage = 0]() mutable {
        for (auto *top : QGuiApplication::topLevelWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(top);
            if (!window || !window->isVisible()) continue;
            // A fresh profile displays a modal consent prompt over the file rows.
            if (auto *dialog = window->findChild<QObject *>("telemetryDialog");
                dialog && dialog->property("visible").toBool()) {
                for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                    QKeyEvent key(type, Qt::Key_Escape, Qt::NoModifier);
                    QCoreApplication::sendEvent(window, &key);
                }
                return;
            }
            static int frames = 0;
            if (++frames % 25 == 0)
                window->grabWindow().save(qEnvironmentVariable("TMPDIR") + "/diagnostic.png");
            QList<QQuickItem *> items;
            collect(window->contentItem(), stage ? "gridCachedThumbnail" : "listCachedThumbnail", items);
            if (items.size() != 2) continue;
            const auto shot = window->grabWindow();
            if (shot.isNull()) continue;
            QSet<QString> seen;
            for (auto *item : items) {
                const auto name = item->property("entryId").toUrl().fileName();
                if (name != "a.png" && name != "b.png") continue;
                const auto center = item->mapToScene(item->boundingRect().center());
                const auto pixel = (center * shot.devicePixelRatio()).toPoint();
                if (!shot.valid(pixel)) continue;
                const QColor expected = name == "b.png" ? Qt::blue : stage == 2 ? Qt::green : Qt::red;
                // The grid rendered a solid red fixture as (255,1,0).
                // Bound roundoff to one 8-bit level and check nine opaque pixels.
                bool matches = true;
                for (int dy : {-2, 0, 2}) {
                    for (int dx : {-2, 0, 2}) {
                        const QPoint sample = pixel + QPoint(dx, dy);
                        if (!shot.valid(sample)) { matches = false; continue; }
                        const QColor got = shot.pixelColor(sample);
                        matches &= got.alpha() == 255 && qAbs(got.red() - expected.red()) <= 1
                            && qAbs(got.green() - expected.green()) <= 1
                            && qAbs(got.blue() - expected.blue()) <= 1;
                    }
                }
                if (matches) seen.insert(name);
                else if (frames % 20 == 0) qInfo() << name << pixel << shot.pixelColor(pixel);
            }
            if (seen.size() != 2) continue;
            shot.save(qEnvironmentVariable("TMPDIR") + QString("/stage%1.png").arg(stage));
            qInfo("ATLAS_APP stage=%d images=2 samples=18", stage);
            ++stage;
            if (stage == 1) {
                for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                    QKeyEvent key(type, Qt::Key_1, Qt::ControlModifier);
                    QCoreApplication::sendEvent(window, &key);
                }
            } else if (stage == 3) {
                timer->stop();
                // Measure the full window separately, after all readbacks.
                atlasStart(window);
                QObject::connect(window, &QQuickWindow::frameSwapped, window,
                                 [window, remaining = 10]() mutable {
                    if (remaining <= 0) return;
                    if (--remaining) {
                        window->update();
                        return;
                    }
                    const int peak = atlasFinish();
                    qInfo("ATLAS_WINDOW peak=%d", peak);
                    QCoreApplication::exit(peak > 0 ? 0 : 74);
                }, Qt::QueuedConnection);
                window->update();
            }
            return;
        }
    });
    timer->start(100);
    QTimer::singleShot(30000, timer, [] { QCoreApplication::exit(73); });
}
}
Q_COREAPP_STARTUP_FUNCTION(start)
