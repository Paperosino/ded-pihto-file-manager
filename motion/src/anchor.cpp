#include "anchor.h"
#include <QPainterPath>
#include <QUuid>

MotionAnchor::MotionAnchor(QObject *parent) : QObject(parent) {
    connect(this, &MotionAnchor::motionKeyChanged, this, &MotionAnchor::invalidate);
    connect(this, &MotionAnchor::generationChanged, this, &MotionAnchor::invalidate);
    connect(this, &MotionAnchor::windowChanged, this, &MotionAnchor::invalidate);
    invalidate();
}

void MotionAnchor::invalidate() {
    token_ = QUuid::createUuid().toString(QUuid::WithoutBraces);
}

void MotionAnchor::setItem(QQuickItem *value) {
    if (item_ == value)
        return;
    disconnect(destroyed_);
    disconnect(moved_);
    item_ = value;
    if (value) {
        destroyed_ = connect(value, &QObject::destroyed, this, [this] {
            item_.clear();
            emit windowChanged();
            emit itemChanged();
        });
        moved_ = connect(value, &QQuickItem::windowChanged, this, &MotionAnchor::windowChanged);
    }
    emit windowChanged();
    emit itemChanged();
}

static QPainterPath outline(QQuickItem *item) {
    const auto rect = item->boundingRect();
    QPainterPath path;
    if (!rect.isEmpty()) {
        path.moveTo(item->mapToScene(rect.topLeft()));
        path.lineTo(item->mapToScene(rect.topRight()));
        path.lineTo(item->mapToScene(rect.bottomRight()));
        path.lineTo(item->mapToScene(rect.bottomLeft()));
        path.closeSubpath();
    }
    return path;
}

QVariantMap MotionAnchor::resolve() const {
    auto *win = window();
    QRectF rect, visible;
    if (win && item_ && item_->parentItem()) {
        auto area = outline(item_);
        rect = area.boundingRect();
        QPainterPath viewport;
        // During a resize the native window may already have the next size.
        // Clip against the same Quick layout that produced the item geometry.
        viewport.addRect(win->contentItem()->boundingRect());
        area = area.intersected(viewport);
        for (auto *p = item(); p && !area.isEmpty(); p = p->parentItem()) {
            if (!p->isVisible() || p->opacity() <= 0) {
                area.clear();
                break;
            }
            if (p->clip())
                area = area.intersected(outline(p));
        }
        if (win->isVisible() && win->visibility() != QWindow::Minimized)
            visible = area.boundingRect();
    }
    return {{"motionKey", key_}, {"generation", generation_}, {"token", token_},
            {"window", QVariant::fromValue(win)}, {"rect", rect}, {"visibleRect", visible},
            {"available", !key_.isEmpty() && !generation_.isEmpty() && !visible.isEmpty()}};
}

bool MotionAnchor::isCurrent(const QVariantMap &snapshot) const {
    return snapshot.value("token").toString() == token_ && snapshot.value("available").toBool()
        && snapshot == resolve();
}
