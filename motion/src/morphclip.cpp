#include "morphclip.h"
#include <QQuickWindow>
#include <QPainterPath>
#include <QMatrix4x4>

namespace {
class Mapping final : public QQuickTransform {
public:
    explicit Mapping(QQuickItem *node) : QQuickTransform(node) { appendToItem(node); }
    void applyTo(QMatrix4x4 *matrix) const override { *matrix *= value_; }
    void set(const QTransform &transform) {
        QMatrix4x4 next(transform);
        if (value_ == next) return;
        value_ = next;
        update();
    }
private:
    QMatrix4x4 value_;
};

QQuickItem *node(QQuickItem *parent) {
    auto *item = new QQuickItem(parent);
    new Mapping(item);
    return item;
}

void mapNode(QQuickItem *item, const QTransform &transform) {
    auto list = item->transform();
    static_cast<Mapping *>(list.at(&list,0))->set(transform);
}

bool affine(QQuickItem *item, QTransform &toScene) {
    if (!item || !item->window()) return false;
    bool ok = false;
    toScene = item->itemTransform(item->window()->contentItem(), &ok);
    return ok && toScene.isAffine() && toScene.isInvertible();
}
}

MotionMorphClip::MotionMorphClip(QQuickItem *parent) : QQuickItem(parent), plane_(node(this)) {}

QRectF MotionMorphClip::endpoint(QQuickItem *item) const {
    QTransform map;
    if (!item || !window() || item->window()!=window() || !affine(item,map)) return {};
    QPainterPath area;
    area.addRect(item->boundingRect());
    area = map.map(area);
    for (auto *p=item->parentItem(); p; p=p->parentItem()) {
        if (!p->clip()) continue;
        if (!affine(p,map)) return {};
        QPainterPath clip;
        clip.addRect(p->clipRect());
        area = area.intersected(map.map(clip));
    }
    return area.boundingRect();
}

bool MotionMorphClip::sync(QQuickItem *source, QQuickItem *target) {
    QTransform previous;
    if (!affine(this,previous)) return false;
    QList<QQuickItem *> shared;
    for (auto *p=source ? source->parentItem() : nullptr; p; p=p->parentItem()) {
        if (p->clip() && target && p->isAncestorOf(target)) shared.prepend(p);
    }
    // Each clipping rectangle lives in its owner's coordinate system.
    // Compose relative transforms so rotations are not replaced by bounding boxes.
    QQuickItem *parent=this;
    for (qsizetype i=0; i<shared.size(); ++i) {
        auto *owner=shared[i];
        QTransform map;
        if (!affine(owner,map)) return false;
        const auto rect=owner->clipRect();
        map.translate(rect.x(),rect.y());
        if (i==clips_.size()) {
            clips_.append(node(parent));
            clips_.last()->setClip(true);
        }
        auto *clip=clips_[i];
        clip->setSize(rect.size());
        mapNode(clip,map * previous.inverted());
        previous=map;
        parent=clip;
    }
    plane_->setParentItem(parent);
    mapNode(plane_,previous.inverted());
    while (clips_.size()>shared.size()) delete clips_.takeLast();
    return true;
}
