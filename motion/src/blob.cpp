#include "blob.h"
#include <QPainter>
#include <QQuickWindow>
#include <QSGRectangleNode>
#include <QMouseEvent>
#include <QPainterPath>
#include <algorithm>
#include <cmath>

MotionBlobSurface::MotionBlobSurface(QQuickItem *parent) : MotionPaintedSurface(parent) {
    connect(this, &MotionBlobSurface::shadowChanged, this, [this] { update(); });
    connect(this, &MotionBlobSurface::placementChanged, this, [this] { update(); });
    connect(this, &MotionBlobSurface::colorChanged, this, [this] { update(); });
}

static QVariantMap placePanel(QRectF anchor, QRectF available, int edge, double gap,
                              double join, double corner, double width, double height,
                              bool allowFlip) {
    const QVariantMap empty{{"edge", 0}, {"body", QRectF()}, {"join", QRectF()}, {"box", QRectF()}};
    for (double v : {anchor.x(), anchor.y(), anchor.width(), anchor.height(), available.x(),
                     available.y(), available.width(), available.height(), gap, join, corner, width, height})
        if (!std::isfinite(v))
            return empty;
    if (anchor.isEmpty() || available.isEmpty())
        return empty;
    anchor = anchor.intersected(available);
    if (anchor.isEmpty() || width <= 0 || height <= 0)
        return empty;
    gap = std::max(0., gap);
    join = std::max(0., join);
    if (edge != Qt::TopEdge && edge != Qt::BottomEdge && edge != Qt::LeftEdge && edge != Qt::RightEdge)
        return empty;
    const bool vertical = edge == Qt::TopEdge || edge == Qt::BottomEdge;
    // Compute placement with the panel extending down, transpose for horizontal edges.
    auto transpose = [vertical](QRectF r) {
        return vertical ? r : QRectF(r.y(), r.x(), r.height(), r.width());
    };
    auto a = transpose(anchor), bounds = transpose(available);
    if (!vertical)
        std::swap(width, height);
    bool forward = edge == Qt::BottomEdge || edge == Qt::RightEdge;
    const double after = bounds.bottom() - a.bottom() - gap;
    const double before = a.top() - bounds.top() - gap;
    const double desired = height + join;
    if (allowFlip && (forward ? (after < desired && before > after) : (before < desired && after > before)))
        forward = !forward;
    const double room = forward ? after : before;
    if (room <= 0)
        return empty;
    const int actual = vertical ? (forward ? Qt::BottomEdge : Qt::TopEdge)
                                : (forward ? Qt::RightEdge : Qt::LeftEdge);
    width = std::min(width, bounds.width());
    const double depth = std::min({join, room / 3, width / 2});
    height = std::min(height, room - depth);
    const double left = std::clamp(a.center().x() - width / 2, bounds.left(), std::max(bounds.left(), bounds.right() - width));
    const double seam = forward ? a.bottom() + gap : a.top() - gap;
    QRectF body(left, forward ? seam + depth : seam - depth - height, width, height);
    const double l = std::max(a.left(), left - depth);
    const double r = std::min(a.right(), left + width + depth);
    if (r <= l)
        return empty;
    QRectF neck(l, forward ? seam : seam - depth, r - l, depth);
    QRectF box(std::min(l, left), forward ? seam : body.top(),
               std::max(r, body.right()) - std::min(l, left), height + depth);
    const auto contact = gap == 0 ? anchor : QRectF{};
    return {{"contact", contact}, {"bounds", transpose(box).united(contact)}, {"edge", actual}, {"body", transpose(body)}, {"join", transpose(neck)},
            {"box", transpose(box)}, {"corner", std::clamp(corner, 0., std::min(width, height) / 2)}};
}

QVariantMap MotionBlobSurface::place(QRectF anchor, QRectF available, int edge, double gap,
                                     double join, double corner, double width, double height) const {
    return placePanel(anchor, available, edge, gap, join, corner, width, height, true);
}

QVariantMap MotionBlobSurface::stablePlace(QRectF anchor, QRectF available, int edge, double gap,
                                           double join, double corner, double width, double height) {
    auto result = place(anchor, available, edge, gap, join, corner, width, height);
    const int next = result.value("edge").toInt();
    // Compare with the last decisive area, not the last sample. A slow
    // resize must eventually cross the threshold even in single-dp steps.
    if (previousEdge_ && preference_ == edge && anchor == referenceAnchor_
        && available != referenceArea_
        && std::abs(available.left()-referenceArea_.left()) <= 1
        && std::abs(available.right()-referenceArea_.right()) <= 1
        && std::abs(available.top()-referenceArea_.top()) <= 1
        && std::abs(available.bottom()-referenceArea_.bottom()) <= 1) {
        if (next == previousEdge_) return result;
        auto retained = placePanel(anchor,available,previousEdge_,gap,join,corner,width,height,false);
        if (retained.value("edge").toInt()) return retained;
    }
    referenceArea_ = available;
    referenceAnchor_ = anchor;
    previousEdge_ = next;
    preference_ = edge;
    return result;
}

QVariantMap MotionBlobSurface::reveal(QVariantMap layout, double progress) const {
    const int edge = layout.value("edge").toInt();
    if (!edge || progress >= 1)
        return layout;
    if (!std::isfinite(progress) || progress <= 0)
        return {{"edge",0}};
    const bool vertical = edge == Qt::TopEdge || edge == Qt::BottomEdge;
    const bool forward = edge == Qt::BottomEdge || edge == Qt::RightEdge;
    auto transpose = [vertical](QRectF r) {
        return vertical ? r : QRectF(r.y(),r.x(),r.height(),r.width());
    };
    auto body = transpose(layout.value("body").toRectF());
    auto neck = transpose(layout.value("join").toRectF());
    const double seam = forward ? neck.top() : neck.bottom();
    const double spread = std::min(progress / 0.10, 1.);
    const double t = std::clamp((progress - 0.10) / 0.90, 0., 1.);
    const double length = body.height() * (1 - (1-t)*(1-t)*(1-t));
    const double center = neck.center().x();
    const double depth = neck.height() * spread;
    const double end = forward ? seam+depth : seam-depth;
    neck = QRectF(center-neck.width()*spread/2, std::min(seam,end), neck.width()*spread, depth);
    body = QRectF(center+(body.left()-center)*spread, forward ? end : end-length,
                  body.width()*spread, length);
    const double left = std::min(neck.left(),body.left());
    const double right = std::max(neck.right(),body.right());
    QRectF box(left, forward ? seam : body.top(), right-left, depth+length);
    layout["spread"] = spread;
    layout["join"] = transpose(neck);
    layout["box"] = transpose(box);
    layout["body"] = transpose(body);
    layout["corner"] = std::min(layout.value("corner").toDouble(),length/2);
    return layout;
}

MotionBlobSurface::Paths MotionBlobSurface::paths(const QVariantMap &layout,
                                                   const QTransform &boxToDevice) {
    const int edge = layout.value("edge").toInt();
    if (!edge)
        return {};
    const auto box = layout.value("box").toRectF();
    const auto body = layout.value("body").toRectF().translated(-box.topLeft());
    const auto join = layout.value("join").toRectF().translated(-box.topLeft());
    const double c = layout.value("corner").toDouble();
    const bool vertical = edge == Qt::TopEdge || edge == Qt::BottomEdge;
    const bool forward = edge == Qt::BottomEdge || edge == Qt::RightEdge;
    const double l = vertical ? body.left() : body.top();
    const double r = vertical ? body.right() : body.bottom();
    const double a = vertical ? join.left() : join.top();
    const double b = vertical ? join.right() : join.bottom();
    const double d = vertical ? join.height() : join.width();
    const double h = vertical ? box.height() : box.width();
    constexpr double k = 0.55228474983;
    QPainterPath p;
    p.moveTo(a, 0);
    const auto contact = layout.value("contact").toRectF().translated(-box.topLeft());
    const double sign = forward ? 1 : -1;
    const double offset = forward ? 0 : h;
    const QTransform direction = vertical ? QTransform(1,0,0,sign,0,offset)
                                          : QTransform(0,1,sign,0,offset,0);
    QPainterPath outline = p;
    if (!contact.isEmpty()) {
        const auto button = direction.inverted().mapRect(contact);
        outline.lineTo(button.left(),0);
        outline.lineTo(button.topLeft());
        outline.lineTo(button.topRight());
        outline.lineTo(button.right(),0);
        // Align the overlap with a device pixel boundary. Keep the
        // button's interior transparent so its label remains untouched.
        const auto transform = direction * boxToDevice;
        const auto origin = transform.map(QPointF(a,-0.5));
        const auto snapped = transform.inverted().map(QPointF(qRound(origin.x()),qRound(origin.y())));
        const double y = std::clamp(snapped.y(), button.top(), 0.);
        p.lineTo(a,y);
        p.lineTo(b,y);
    }
    // A broad support may leave different overhangs at either edge.
    // Use a circular fillet per side, then continue along the straight wall.
    const double leftRadius = std::clamp(l-a, 0., d);
    const double rightRadius = std::clamp(b-r, 0., d);
    const auto finish = [&](QPainterPath &p) {
        p.lineTo(b, 0);
        if (b >= r)
            p.cubicTo(b - (b-r)*k, 0, r, rightRadius*(1-k), r, rightRadius);
        else
            p.cubicTo(b, d*k, r, d*(1-k), r, d);
        p.lineTo(r, h-c);
        p.cubicTo(r, h-c+k*c, r-c+k*c, h, r-c, h);
        p.lineTo(l+c, h);
        p.cubicTo(l+c-k*c, h, l, h-c+k*c, l, h-c);
        p.lineTo(l, a <= l ? leftRadius : d);
        if (a <= l)
            p.cubicTo(l, leftRadius*(1-k), a+(l-a)*k, 0, a, 0);
        else
            p.cubicTo(l, d*(1-k), a, d*k, a, 0);
        p.closeSubpath();
    };
    finish(p);
    finish(outline);
    return {direction.map(p), direction.map(outline)};
}

// Cover the failed frame itself before the queued GUI fallback can run.
QSGNode *MotionBlobSurface::emergencyBackground() {
    const auto body = placement_.value("body").toRectF();
    if (body.isEmpty() || !window()) return nullptr;
    auto *node = window()->createRectangleNode();
    if (node) {
        node->setRect(body.translated(-position()));
        node->setColor(color_);
    }
    return node;
}

void MotionBlobSurface::paint(QPainter *painter) {
    if (!painter || !painter->isActive()) { rejectSurface(); return; }
    if (!placement_.value("edge").toInt())
        return;
    const auto box = placement_.value("box").toRectF();
    const auto curves = paths(placement_, QTransform::fromTranslate(
        box.x()-x(),box.y()-y()) * painter->deviceTransform());
    painter->setRenderHint(QPainter::Antialiasing);
    painter->translate(box.topLeft() - position());
    const auto &shape = curves.outline;
    if (shadowRadius_ > 0 && shadowColor_.alpha()) {
        painter->save();
        QPainterPath exterior;
        exterior.addRect(shape.boundingRect().adjusted(-shadowRadius_,-shadowRadius_,
                                                       shadowRadius_,shadowRadius_));
        exterior.addPath(shape);
        painter->setClipPath(exterior, Qt::IntersectClip);
        constexpr int layers = 12;
        auto ink = shadowColor_;
        const double spread = placement_.value("spread", 1.).toDouble();
        ink.setAlphaF(1 - std::pow(1 - shadowColor_.alphaF() * spread, 1.0 / layers));
        for (int i=1; i<=layers; ++i) {
            const double radius = shadowRadius_ * std::pow(double(i)/layers, 1.6);
            painter->strokePath(shape, QPen(ink, 2*radius, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        }
        painter->restore();
    }
    painter->fillPath(curves.fill, color_);
}

MotionBlobMask::MotionBlobMask(QQuickItem *parent) : QQuickItem(parent) {
    setFiltersChildMouseEvents(true);
}

bool MotionBlobMask::childMouseEventFilter(QQuickItem *item, QEvent *event) {
    if (event->type() == QEvent::MouseButtonPress || event->type() == QEvent::MouseButtonDblClick) {
        const auto *mouse = static_cast<QMouseEvent *>(event);
        if (!contains(mapFromScene(mouse->scenePosition()))) {
            event->ignore();
            return true;
        }
    }
    if (event->type() == QEvent::MouseButtonRelease) {
        const auto *mouse = static_cast<QMouseEvent *>(event);
        if (!contains(mapFromScene(mouse->scenePosition()))) {
            item->ungrabMouse();
            return true;
        }
    }
    return QQuickItem::childMouseEventFilter(item,event);
}
