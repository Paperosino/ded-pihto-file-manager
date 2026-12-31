#pragma once
#include <QObject>
#include <QSizeF>
#include <QtQml/qqmlregistration.h>
#include <algorithm>
#include <cmath>
#include <limits>

// Keep the requested radius across resizes. Only presentation is constrained.
class MotionBounds : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QSizeF requestedSize READ requestedSize WRITE setRequestedSize NOTIFY changed FINAL)
    Q_PROPERTY(double requestedRadius READ requestedRadius WRITE setRequestedRadius NOTIFY changed FINAL)
    Q_PROPERTY(double requestedOpacity READ requestedOpacity WRITE setRequestedOpacity NOTIFY changed FINAL)
    Q_PROPERTY(double width READ width NOTIFY changed FINAL)
    Q_PROPERTY(double height READ height NOTIFY changed FINAL)
    Q_PROPERTY(double radius READ radius NOTIFY changed FINAL)
    Q_PROPERTY(double opacity READ opacity NOTIFY changed FINAL)

public:
    using QObject::QObject;
    QSizeF requestedSize() const { return size_; }
    double requestedRadius() const { return radius_; }
    double requestedOpacity() const { return opacity_; }
    double width() const { return std::max(0.0, size_.width()); }
    double height() const { return std::max(0.0, size_.height()); }
    double radius() const { return std::clamp(radius_, 0.0, std::min(width(), height()) / 2); }
    double opacity() const { return std::clamp(opacity_, 0.0, 1.0); }

    void setRequestedSize(QSizeF size) {
        if (!std::isfinite(size.width()) || !std::isfinite(size.height())
            || size.width() > std::numeric_limits<float>::max()
            || size.height() > std::numeric_limits<float>::max()
            || (size.width() == size_.width() && size.height() == size_.height()))
            return;
        size_ = size;
        emit changed();
    }
    void setRequestedRadius(double radius) {
        if (!std::isfinite(radius) || radius == radius_)
            return;
        radius_ = radius;
        emit changed();
    }
    void setRequestedOpacity(double opacity) {
        if (!std::isfinite(opacity) || opacity == opacity_)
            return;
        opacity_ = opacity;
        emit changed();
    }

signals:
    void changed();

private:
    QSizeF size_{0, 0};
    double radius_ = 0;
    double opacity_ = 1;
};
