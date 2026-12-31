#include "driver.h"
#include <QMouseEvent>
#include <QPointer>
#include <cmath>

MotionDriver::MotionDriver(QQuickItem *parent) : QQuickItem(parent) {
    setAcceptTouchEvents(true);
    setAcceptedMouseButtons(Qt::LeftButton);
}

bool MotionDriver::accept(Source source, Phase phase, QPointF point, quint64 ms, int id) {
    if (id < 0 || !std::isfinite(point.x()) || !std::isfinite(point.y()))
        return false;
    if (phase == Start ? active() : source != source_ || id != id_ || ms < time_)
        return false;
    position_ = point;
    time_ = ms;
    id_ = id;
    source_ = phase == End || phase == Abort ? Idle : source;
    QPointer<MotionDriver> guard(this);
    switch (phase) {
    case Start: emit began(point, ms, id); break;
    case Move: emit moved(point, ms, id); break;
    case End: emit released(point, ms, id); break;
    case Abort: emit cancelled(point, ms, id); break;
    }
    if (guard)
        emit sampleChanged();
    return true;
}

bool MotionDriver::begin(QPointF p, quint64 ms, int id) { return accept(External, Start, p, ms, id); }
bool MotionDriver::update(QPointF p, quint64 ms, int id) { return accept(External, Move, p, ms, id); }
bool MotionDriver::release(QPointF p, quint64 ms, int id) { return accept(External, End, p, ms, id); }
bool MotionDriver::cancel(QPointF p, quint64 ms, int id) { return accept(External, Abort, p, ms, id); }

void MotionDriver::ungrab(Source source) {
    if (source_ == source)
        accept(source, Abort, position_, time_, id_);
}

void MotionDriver::mouseUngrabEvent() { ungrab(Mouse); }
void MotionDriver::touchUngrabEvent() { ungrab(Touch); }

void MotionDriver::mouse(QMouseEvent *event, Phase phase) {
    event->setAccepted(event->source() == Qt::MouseEventNotSynthesized
        && (phase == Move || event->button() == Qt::LeftButton)
        && accept(Mouse, phase, event->position(), event->timestamp(), 0));
}

void MotionDriver::mousePressEvent(QMouseEvent *event) { mouse(event, Start); }
void MotionDriver::mouseMoveEvent(QMouseEvent *event) { mouse(event, Move); }
void MotionDriver::mouseReleaseEvent(QMouseEvent *event) { mouse(event, End); }

void MotionDriver::touchEvent(QTouchEvent *event) {
    if (event->type() == QEvent::TouchCancel) {
        event->accept();
        ungrab(Touch);
        return;
    }
    for (const auto &point : event->points()) {
        using State = QEventPoint::State;
        if (active() ? source_ != Touch || id_ != point.id() : point.state() != State::Pressed)
            continue;
        if (point.state() == State::Stationary) {
            event->accept();
            return;
        }
        const auto phase = point.state() == State::Pressed ? Start
                         : point.state() == State::Released ? End : Move;
        event->setAccepted(accept(Touch, phase, point.position(), event->timestamp(), point.id()));
        return;
    }
    event->ignore();
}
