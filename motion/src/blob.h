#pragma once
#include <QQuickPaintedItem>
#include <QPainterPath>
#include <QtQml/qqmlregistration.h>

class MotionBlobSurface : public QQuickPaintedItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap placement MEMBER placement_ NOTIFY placementChanged FINAL)
    Q_PROPERTY(QColor color MEMBER color_ NOTIFY colorChanged FINAL)
    Q_PROPERTY(QColor shadowColor MEMBER shadowColor_ NOTIFY shadowChanged FINAL)
    Q_PROPERTY(qreal shadowRadius MEMBER shadowRadius_ NOTIFY shadowChanged FINAL)
public:
    explicit MotionBlobSurface(QQuickItem *parent = nullptr);
    Q_INVOKABLE QVariantMap place(QRectF anchor, QRectF available, int edge, double gap,
                                  double join, double corner, double width, double height) const;
    Q_INVOKABLE QVariantMap stablePlace(QRectF anchor, QRectF available, int edge, double gap,
                                       double join, double corner, double width, double height);
    Q_INVOKABLE QVariantMap reveal(QVariantMap layout, double progress) const;
    struct Paths { QPainterPath fill, outline; };
    static Paths paths(const QVariantMap &layout, const QTransform &boxToDevice);
    void paint(QPainter *painter) override;
signals:
    void placementChanged();
    void colorChanged();
    void shadowChanged();
private:
    QRectF referenceArea_, referenceAnchor_;
    int previousEdge_ = 0, preference_ = 0;
    QVariantMap placement_;
    QColor color_, shadowColor_;
    qreal shadowRadius_ = 0;
};
