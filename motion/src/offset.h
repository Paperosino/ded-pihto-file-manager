#pragma once
#include "scalar.h"
#include <QMatrix4x4>
#include <limits>
#include <QQuickItem>

class MotionOffset : public QQuickTransform {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MotionScalar *channel READ channel WRITE setChannel NOTIFY channelChanged REQUIRED FINAL)
    Q_PROPERTY(QPointF travel READ travel WRITE setTravel NOTIFY travelChanged FINAL)

public:
    using QQuickTransform::QQuickTransform;
    MotionScalar *channel() const { return channel_; }
    QPointF travel() const { return travel_; }

    void setChannel(MotionScalar *next) {
        if (next == channel_ || qobject_cast<MotionOpacity *>(next))
            return;
        disconnect(sampled_);
        disconnect(disposed_);
        channel_ = next;
        if (next) {
            sampled_ = connect(next, &MotionScalar::sampled, this, [this] { update(); });
            disposed_ = connect(next, &QObject::destroyed, this, [this] {
                channel_.clear();
                update();
                emit channelChanged();
            });
        }
        update();
        emit channelChanged();
    }

    void setTravel(QPointF travel) {
        if (!qIsFinite(travel.x()) || !qIsFinite(travel.y()) || travel == travel_
            || qAbs(travel.x()) > std::numeric_limits<float>::max()
            || qAbs(travel.y()) > std::numeric_limits<float>::max())
            return;
        travel_ = travel;
        update();
        emit travelChanged();
    }

    void applyTo(QMatrix4x4 *matrix) const override {
        if (channel_) {
            const QPointF delta = travel_ * channel_->value();
            if (qAbs(delta.x()) <= std::numeric_limits<float>::max()
                && qAbs(delta.y()) <= std::numeric_limits<float>::max())
                matrix->translate(delta.x(), delta.y());
        }
    }

signals:
    void channelChanged();
    void travelChanged();

private:
    QPointer<MotionScalar> channel_;
    QMetaObject::Connection sampled_, disposed_;
    QPointF travel_;
};
