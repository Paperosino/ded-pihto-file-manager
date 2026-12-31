#include "morphimage.h"
#include <QPainter>
#include <QQuickWindow>
#include <QPainterPath>
#include <algorithm>
#include <cmath>

MotionMorphImage::MotionMorphImage(QQuickItem *parent) : MotionPaintedSurface(parent) {
    auto repaint = [this] { update(); };
    connect(this, &MotionMorphImage::imageChanged, this, repaint);
    connect(this, &MotionMorphImage::radiusChanged, this, repaint);
    connect(this, &MotionMorphImage::radiiChanged, this, repaint);
    connect(this, &MotionMorphImage::maskChanged, this, repaint);
    connect(this, &MotionMorphImage::drawChanged, this, repaint);
    connect(this, &MotionMorphImage::focalPointChanged, this, repaint);
    connect(this, &MotionMorphImage::coverChanged, this, repaint);
    connect(this, &MotionMorphImage::backgroundChanged, this, repaint);
}

QRectF MotionMorphImage::placement(QSizeF source, QSizeF surface, QPointF focus, bool cover) const {
    if (source.isEmpty() || surface.isEmpty())
        return {};
    const auto x = surface.width()/source.width(), y = surface.height()/source.height();
    const auto size = source * (cover ? std::max(x, y) : std::min(x, y));
    // Center the point of interest up to the nearest crop or letterbox limit.
    auto origin = [](double extent, double scaled, double coordinate) {
        const double point = std::isfinite(coordinate) ? std::clamp(coordinate, 0., 1.) : .5;
        const double slack = extent - scaled;
        return std::clamp(extent/2 - point*scaled, std::min(0., slack), std::max(0., slack));
    };
    return {QPointF(origin(surface.width(), size.width(), focus.x()),
                    origin(surface.height(), size.height(), focus.y())), size};
}

void MotionMorphImage::paint(QPainter *painter) {
    if (!painter || !painter->isActive()) { rejectSurface(); return; }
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
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setRenderHint(QPainter::SmoothPixmapTransform);
    const bool simple = window()
        && window()->rendererInterface()->graphicsApi() == QSGRendererInterface::Software
        && tl == tr && tl == br && tl == bl;
    if (simple && tl == 0) {
        painter->setClipRect(mask);
    } else if (simple) {
        QPainterPath rounded;
        rounded.addRoundedRect(mask, tl, tl, Qt::AbsoluteSize);
        painter->setClipPath(rounded);
    } else {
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
        painter->setClipPath(outline);
    }
    painter->fillRect(box, background_);
    if (!draw_ || !ready())
        return;
    const auto destination = placement(image_.size(), box.size(), focus_, cover_);
    painter->drawImage(destination, image_, QRectF(image_.rect()));
}
