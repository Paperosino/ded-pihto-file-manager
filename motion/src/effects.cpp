#include "effects.h"
#include <QQuickWindow>
#include <QSGNode>
#include <QSGRectangleNode>
#include <algorithm>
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
    if (width() > 0 && height() > 0) {
        const auto scale = window() ? window()->effectiveDevicePixelRatio() : 1.;
        // Reserve a painter image and an uploaded texture for each of the
        // old/new sizes during replacement. Include the explicit texture
        // size, which a consumer may set independently of item geometry.
        const auto physical = [scale](double extent, int texture) {
            return std::ceil(std::max(std::ceil(extent), double(texture)) * scale);
        };
        const double bytes = 4. * physical(width(), textureSize().width())
                                * physical(height(), textureSize().height());
        constexpr double transitionBytes = 32 * 1024 * 1024;
        // A full mip chain can nearly double a one-pixel-wide texture.
        const int copies = mipmap() ? 6 : 4;
        const double limit = transitionBytes / (copies * simultaneousLayers());
        if (!std::isfinite(bytes) || bytes > limit ||
            (effects_ && (effects_->level() >= MotionEffects::SimpleMask ||
                          (effects_->budget() && bytes > effects_->budget())))) {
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
