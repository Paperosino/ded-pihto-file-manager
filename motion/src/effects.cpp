#include "effects.h"
#include <QQuickWindow>
#include <QSGNode>
#include <QSGRectangleNode>
#include <cmath>

void MotionPaintedSurface::setEffects(MotionEffects *effects) {
    if (effects_ == effects) return;
    disconnect(changed_);
    effects_ = effects;
    if (effects)
        changed_ = connect(effects, &MotionEffects::changed, this, [this] { update(); });
    update();
    emit effectsChanged();
}

void MotionPaintedSurface::rejectSurface() {
    if (!effects_ || effects_->level() >= MotionEffects::SimpleMask) return;
    const auto revision = effects_->generation();
    QMetaObject::invokeMethod(this, [this, revision, owner = effects_] {
        if (owner && owner == effects_ && revision == owner->generation())
            owner->unavailable();
    }, Qt::QueuedConnection);
}

QSGNode *MotionPaintedSurface::updatePaintNode(QSGNode *old, UpdatePaintNodeData *data) {
    if (effects_ && width() > 0 && height() > 0) {
        const auto scale = window() ? window()->effectiveDevicePixelRatio() : 1.;
        const auto bytes = 4. * std::ceil(width()*scale) * std::ceil(height()*scale);
        if (effects_->level() >= MotionEffects::SimpleMask ||
            (effects_->budget() && bytes > effects_->budget())) {
            delete old;
            rejectSurface();
            return emergencyBackground();
        }
    }
    // A native rectangle from the previous rejection is not a painter node.
    if (dynamic_cast<QSGRectangleNode *>(old)) {
        delete old;
        old = nullptr;
    }
    auto *node = QQuickPaintedItem::updatePaintNode(old,data);
    if (!node && width() > 0 && height() > 0) {
        rejectSurface();
        return emergencyBackground();
    }
    return node;
}
