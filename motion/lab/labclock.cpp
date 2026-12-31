#include "labclock.h"
#include <QTemporaryFile>
#include <QStandardPaths>
#include <QDir>
#include <QMouseEvent>
#include <QCoreApplication>

QString LabClock::saveTrace(const QString &json) {
    auto root = QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation);
    if (root.isEmpty() || !QDir().mkpath(root))
        return {};
    QTemporaryFile output(root + "/MotionLab-XXXXXX.json");
    const auto bytes = json.toUtf8();
    if (!output.open() || output.write(bytes) != bytes.size() || !output.flush())
        return {};
    output.setAutoRemove(false);
    return output.fileName();
}

// Use Qt's actual grab and delivery machinery for the scripted pointer scene.
void LabClock::pointer(QQuickItem *area, bool press) {
    if (!area || !window() || area->window() != window())
        return;
    auto p = area->mapToScene({press ? 12. : area->width() * .75, area->height() / 2});
    QMouseEvent event(press ? QEvent::MouseButtonPress : QEvent::MouseMove,
                      p, p, window()->mapToGlobal(p),
                      press ? Qt::LeftButton : Qt::NoButton, Qt::LeftButton, {});
    QCoreApplication::sendEvent(window(), &event);
}

bool LabClock::capture(const QString &path, const QRectF &bounds) {
    if (!window() || bounds.isEmpty()) return false;
    const auto image = window()->grabWindow();
    const auto scale = image.devicePixelRatio();
    const QRect crop = QRectF(bounds.topLeft() * scale, bounds.size() * scale).toAlignedRect();
    QFile out(path);
    return image.rect().contains(crop) && out.open(QIODevice::NewOnly | QIODevice::WriteOnly)
        && image.copy(crop).save(&out, "PNG") && out.flush();
}
