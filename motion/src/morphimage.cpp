#include "morphimage.h"
#include <QPainter>
#include <QPainterPath>
#include <algorithm>

MotionMorphImage::MotionMorphImage(QQuickItem *parent) : QQuickPaintedItem(parent) {
    auto repaint = [this] { update(); };
    connect(this, &MotionMorphImage::imageChanged, this, repaint);
    connect(this, &MotionMorphImage::radiusChanged, this, repaint);
    connect(this, &MotionMorphImage::coverChanged, this, repaint);
    connect(this, &MotionMorphImage::backgroundChanged, this, repaint);
}

void MotionMorphImage::paint(QPainter *painter) {
    if (!ready() || width() <= 0 || height() <= 0)
        return;
    const QRectF box(0, 0, width(), height());
    const double radius = std::clamp(radius_, 0., std::min(width(), height()) / 2);
    QPainterPath outline;
    outline.addRoundedRect(box, radius, radius);
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setRenderHint(QPainter::SmoothPixmapTransform);
    painter->setClipPath(outline);
    painter->fillRect(box, background_);
    const double x = width() / image_.width(), y = height() / image_.height();
    const QSizeF size = QSizeF(image_.size()) * (cover_ ? std::max(x, y) : std::min(x, y));
    QRectF destination(QPointF(), size);
    destination.moveCenter(box.center());
    painter->drawImage(destination, image_, QRectF(image_.rect()));
}
