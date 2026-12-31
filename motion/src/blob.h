#pragma once
#include <QQuickPaintedItem>
#include <QtQml/qqmlregistration.h>

class MotionBlobSurface : public QQuickPaintedItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap placement MEMBER placement_ NOTIFY placementChanged FINAL)
    Q_PROPERTY(QColor color MEMBER color_ NOTIFY colorChanged FINAL)
public:
    explicit MotionBlobSurface(QQuickItem *parent = nullptr);
    Q_INVOKABLE QVariantMap place(QRectF anchor, QRectF available, int edge, double gap,
                                  double join, double corner, double width, double height) const;
    void paint(QPainter *painter) override;
signals:
    void placementChanged();
    void colorChanged();
private:
    QVariantMap placement_;
    QColor color_;
};
