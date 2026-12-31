#pragma once
#include "scalar.h"
#include <QQuickItem>
#include <deque>

// Horizontal two-endpoint control. Pointer positions are normalized by travel.
class MotionDragArea : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MotionScalar *channel READ channel WRITE setChannel NOTIFY channelChanged REQUIRED FINAL)
    Q_PROPERTY(bool selected READ selected WRITE setSelected NOTIFY selectedChanged FINAL)
    Q_PROPERTY(double travel READ travel WRITE setTravel NOTIFY travelChanged FINAL)
    Q_PROPERTY(double speedLimit READ speedLimit WRITE setSpeedLimit NOTIFY speedLimitChanged FINAL)
    Q_PROPERTY(double position READ position NOTIFY moved FINAL)
    Q_PROPERTY(bool driven READ driven NOTIFY moved FINAL)

public:
    explicit MotionDragArea(QQuickItem *parent = nullptr);
    MotionScalar *channel() const { return channel_; }
    void setChannel(MotionScalar *channel);
    bool selected() const { return selected_; }
    void setSelected(bool selected);
    double travel() const { return travel_; }
    void setTravel(double distance);
    double speedLimit() const { return limit_; }
    void setSpeedLimit(double limit);
    bool driven() const { return driven_; }
    double position() const;
    Q_INVOKABLE void cancelGesture();

signals:
    void channelChanged();
    void selectedChanged();
    void travelChanged();
    void speedLimitChanged();
    void moved();
    void proposed(bool endpoint, double velocity);

protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseUngrabEvent() override { cancelGesture(); }

private:
    struct Sample { quint64 ms; double position; };
    void observe(QMouseEvent *event);
    void settle(double velocity);
    double velocity() const;
    QPointer<MotionScalar> channel_;
    QMetaObject::Connection sample_, disposed_;
    std::deque<Sample> history_;
    bool selected_ = false, driven_ = false;
    double travel_ = 1, limit_ = 4, offset_ = 0, current_ = 0;
};
