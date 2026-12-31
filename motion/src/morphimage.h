#pragma once
#include <QImage>
#include <QQuickPaintedItem>
#include <QtQml/qqmlregistration.h>

// Only pre-authorized, already decoded pixels. Never inspect a live delegate.
class MotionMorphImage : public QQuickPaintedItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QImage image MEMBER image_ NOTIFY imageChanged FINAL)
    Q_PROPERTY(bool ready READ ready NOTIFY imageChanged FINAL)
    Q_PROPERTY(double radius MEMBER radius_ NOTIFY radiusChanged FINAL)
    Q_PROPERTY(bool cover MEMBER cover_ NOTIFY coverChanged FINAL)
    Q_PROPERTY(QColor background MEMBER background_ NOTIFY backgroundChanged FINAL)
public:
    explicit MotionMorphImage(QQuickItem *parent = nullptr);
    bool ready() const { return !image_.isNull(); }
    void paint(QPainter *painter) override;
signals:
    void imageChanged();
    void radiusChanged();
    void coverChanged();
    void backgroundChanged();
private:
    QImage image_;
    double radius_ = 0;
    bool cover_ = false;
    QColor background_;
};
