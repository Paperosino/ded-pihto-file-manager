#include "drag.h"
#include <QMouseEvent>
#include <algorithm>
#include <cmath>

MotionDragArea::MotionDragArea(QQuickItem *parent) : QQuickItem(parent) {
    setAcceptedMouseButtons(Qt::LeftButton);
}

void MotionDragArea::setChannel(MotionScalar *next) {
    if (channel_ == next || qobject_cast<MotionCoordinate *>(next) || qobject_cast<MotionOpacity *>(next))
        return;
    disconnect(sample_);
    disconnect(disposed_);
    driven_ = false;
    history_.clear();
    channel_ = next;
    QPointer<MotionDragArea> guard(this);
    if (next) {
        sample_ = connect(next, &MotionScalar::sampled, this, [this] {
            if (!driven_)
                emit moved();
        });
        disposed_ = connect(next, &QObject::destroyed, this, [this] {
            driven_ = false;
            history_.clear();
            channel_.clear();
            QPointer<MotionDragArea> alive(this);
            emit channelChanged();
            if (alive)
                emit moved();
        });
        next->setTarget(selected_);
    }
    if (guard)
        emit channelChanged();
    if (guard)
        emit moved();
}

void MotionDragArea::setSelected(bool selected) {
    if (selected == selected_)
        return;
    selected_ = selected;
    QPointer<MotionDragArea> guard(this);
    if (!driven_ && channel_)
        channel_->setTarget(selected_);
    if (guard)
        emit selectedChanged();
}

void MotionDragArea::setTravel(double distance) {
    if (!std::isfinite(distance) || distance <= 0 || distance == travel_)
        return;
    QPointer<MotionDragArea> guard(this);
    cancelGesture();
    if (guard) {
        travel_ = distance;
        emit travelChanged();
    }
}

void MotionDragArea::setSpeedLimit(double limit) {
    if (std::isfinite(limit) && limit > 0 && limit <= 30 && limit != limit_) {
        limit_ = limit;
        emit speedLimitChanged();
    }
}

double MotionDragArea::position() const {
    return driven_ ? current_ : channel_ ? std::clamp(channel_->value(), 0.0, 1.0) : double(selected_);
}

void MotionDragArea::mousePressEvent(QMouseEvent *event) {
    if (!channel_ || driven_ || event->button() != Qt::LeftButton || !std::isfinite(event->position().x())) {
        event->ignore();
        return;
    }
    current_ = position();
    offset_ = event->position().x() - current_ * travel_;
    driven_ = true;
    history_ = {{event->timestamp(), current_}};
    event->accept();
    QPointer<MotionDragArea> guard(this);
    channel_->skip();
    if (guard)
        emit moved();
}

void MotionDragArea::observe(QMouseEvent *event) {
    const auto now = event->timestamp();
    if (!driven_ || !std::isfinite(event->position().x()) || now < history_.back().ms)
        return;
    current_ = std::clamp((event->position().x() - offset_) / travel_, 0.0, 1.0);
    while (!history_.empty() && now - history_.front().ms > 80)
        history_.pop_front();
    // Coalesce a timestamp, retaining the final coordinate. A reversal
    // starts a new stroke at the last turning point.
    if (!history_.empty() && now == history_.back().ms)
        history_.pop_back();
    if (history_.size() >= 2) {
        const auto last = history_.back();
        for (auto it = history_.rbegin() + 1; it != history_.rend(); ++it) {
            if (it->position == last.position)
                continue;
            if ((current_ - last.position) * (last.position - it->position) < 0)
                history_ = {last};
            break;
        }
    }
    history_.push_back({now, current_});
}

double MotionDragArea::velocity() const {
    if (history_.size() < 2)
        return 0;
    const auto &a = history_.front(), &b = history_.back();
    return std::clamp(1000 * (b.position - a.position) / (b.ms - a.ms), -limit_, limit_);
}

void MotionDragArea::mouseMoveEvent(QMouseEvent *event) {
    if (driven_) {
        observe(event);
        emit moved();
    }
}

void MotionDragArea::mouseReleaseEvent(QMouseEvent *event) {
    if (!driven_ || event->button() != Qt::LeftButton)
        return;
    observe(event);
    const double speed = velocity();
    QPointer<MotionDragArea> guard(this);
    emit proposed(current_ + 0.12 * speed >= 0.5, speed);
    if (guard && driven_)
        settle(speed);
}

void MotionDragArea::cancelGesture() {
    if (driven_)
        settle(0);
}

void MotionDragArea::settle(double speed) {
    driven_ = false;
    history_.clear();
    QPointer<MotionDragArea> guard(this);
    if (channel_)
        channel_->releaseGesture(current_, speed, selected_);
    if (guard)
        emit moved();
}
