#pragma once
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

// Visual-only chain. The final plane is always expressed in window coordinates.
class MotionMorphClip : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickItem *plane READ plane CONSTANT FINAL)
public:
    explicit MotionMorphClip(QQuickItem *parent = nullptr);
    QQuickItem *plane() const { return plane_; }
    Q_INVOKABLE QRectF endpoint(QQuickItem *item) const;
    Q_INVOKABLE bool sync(QQuickItem *source, QQuickItem *target);
private:
    QQuickItem *plane_;
    QList<QQuickItem *> clips_;
};
