#include "morphimage.h"
#include <QPainter>
#include <QPainterPath>
#include <algorithm>

MotionMorphImage::MotionMorphImage(QQuickItem *parent) : QQuickPaintedItem(parent) {
    auto repaint = [this] { update(); };
    connect(this, &MotionMorphImage::imageChanged, this, repaint);
    connect(this, &MotionMorphImage::radiusChanged, this, repaint);
    connect(this, &MotionMorphImage::radiiChanged, this, repaint);
    connect(this, &MotionMorphImage::maskChanged, this, repaint);
    connect(this, &MotionMorphImage::drawChanged, this, repaint);
    connect(this, &MotionMorphImage::coverChanged, this, repaint);
    connect(this, &MotionMorphImage::backgroundChanged, this, repaint);
}

void MotionMorphImage::paint(QPainter *painter) {
    if (mask_.isEmpty() || width() <= 0 || height() <= 0)
        return;
    const QRectF box(0, 0, width(), height());
    const auto mask = box.intersected(QRectF(mask_.x()*width(), mask_.y()*height(),
                                             mask_.width()*width(), mask_.height()*height()));
    if (mask.isEmpty())
        return;
    auto corner = [&](int i) {
        const double r = radii_[i] < 0 ? radius_ : radii_[i];
        return std::clamp(r, 0., std::min(mask.width(), mask.height()) / 2);
    };
    const auto tl = corner(0), tr = corner(1), br = corner(2), bl = corner(3);
    const auto l = mask.left(), t = mask.top(), r = mask.right(), b = mask.bottom();
    QPainterPath outline;
    outline.moveTo(l+tl,t);
    outline.lineTo(r-tr,t);
    outline.arcTo(r-2*tr,t,2*tr,2*tr,90,-90);
    outline.lineTo(r,b-br);
    outline.arcTo(r-2*br,b-2*br,2*br,2*br,0,-90);
    outline.lineTo(l+bl,b);
    outline.arcTo(l,b-2*bl,2*bl,2*bl,-90,-90);
    outline.lineTo(l,t+tl);
    outline.arcTo(l,t,2*tl,2*tl,180,-90);
    outline.closeSubpath();
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setRenderHint(QPainter::SmoothPixmapTransform);
    painter->setClipPath(outline);
    painter->fillRect(box, background_);
    if (!draw_ || !ready())
        return;
    const double x = width() / image_.width(), y = height() / image_.height();
    const QSizeF size = QSizeF(image_.size()) * (cover_ ? std::max(x, y) : std::min(x, y));
    QRectF destination(QPointF(), size);
    destination.moveCenter(box.center());
    painter->drawImage(destination, image_, QRectF(image_.rect()));
}
