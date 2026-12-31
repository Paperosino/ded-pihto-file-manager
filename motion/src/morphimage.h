#pragma once
#include <QImage>
#include <QVector4D>
#include <QQuickPaintedItem>
#include <QtQml/qqmlregistration.h>

// Only pre-authorized, already decoded pixels. Never inspect a live delegate.
class MotionMorphImage : public QQuickPaintedItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QImage image MEMBER image_ NOTIFY imageChanged FINAL)
    Q_PROPERTY(bool ready READ ready NOTIFY imageChanged FINAL)
    Q_PROPERTY(double radius MEMBER radius_ NOTIFY radiusChanged FINAL)
    Q_PROPERTY(QVector4D radii MEMBER radii_ NOTIFY radiiChanged FINAL)
    Q_PROPERTY(QRectF maskRect MEMBER mask_ NOTIFY maskChanged FINAL)
    Q_PROPERTY(bool drawImage MEMBER draw_ NOTIFY drawChanged FINAL)
    Q_PROPERTY(QPointF focalPoint MEMBER focus_ NOTIFY focalPointChanged FINAL)
    Q_PROPERTY(bool cover MEMBER cover_ NOTIFY coverChanged FINAL)
    Q_PROPERTY(QColor background MEMBER background_ NOTIFY backgroundChanged FINAL)
public:
    explicit MotionMorphImage(QQuickItem *parent = nullptr);
    bool ready() const { return !image_.isNull(); }
    Q_INVOKABLE QRectF placement(QSizeF source, QSizeF surface, QPointF focus, bool cover) const;
    void paint(QPainter *painter) override;
signals:
    void imageChanged();
    void radiusChanged();
    void radiiChanged();
    void maskChanged();
    void drawChanged();
    void focalPointChanged();
    void coverChanged();
    void backgroundChanged();
private:
    QImage image_;
    double radius_ = 0;
    QVector4D radii_{-1,-1,-1,-1};
    QRectF mask_{0,0,1,1};
    bool draw_ = true;
    QPointF focus_{0.5, 0.5};
    bool cover_ = false;
    QColor background_;
};
