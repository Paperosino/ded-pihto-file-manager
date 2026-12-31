#include "driver.h"
#include <QMouseEvent>
#include <QGuiApplication>
#include <QStyleHints>
#include <QQuickWindow>
#include <QPointer>
#include <cmath>

MotionDriver::MotionDriver(QQuickItem *parent) : QQuickItem(parent) {
    connect(this, &QQuickItem::windowChanged, this, [this] {
        if (watched_ && watched_ != window())
            ungrab(source_);
    });
    setAcceptTouchEvents(true);
    setAcceptedMouseButtons(Qt::LeftButton);
}

void MotionDriver::setRouting(Routing routing) {
    if (routing == routing_)
        return;
    QPointer<MotionDriver> guard(this);
    if (active())
        ungrab(source_);
    if (guard) {
        routing_ = routing;
        emit routingChanged();
    }
}

bool MotionDriver::takeSystemDrag() {
    if (!active() || !dragging_)
        return false;
    // End local ownership before the native drag enters a nested event loop.
    ungrab(source_);
    return true;
}

bool MotionDriver::eventFilter(QObject *watched, QEvent *event) {
    if (watched != watched_ || !active())
        return false;
    const auto type = event->type();
    if ((type == QEvent::KeyPress || type == QEvent::ShortcutOverride)
        && static_cast<QKeyEvent *>(event)->key() == Qt::Key_Escape) {
        event->accept();
        if (type == QEvent::KeyPress)
            ungrab(source_);
        return true;
    }
    if (type == QEvent::WindowDeactivate || type == QEvent::Hide
        || ((type == QEvent::TouchUpdate || type == QEvent::TouchBegin)
            && source_ == Touch && static_cast<QTouchEvent *>(event)->pointCount() > 1)) {
        QPointer<QObject> alive(watched);
        ungrab(source_);
        return !alive;
    }
    return false;
}

bool MotionDriver::accept(Source source, Phase phase, QPointF point, quint64 ms, int id) {
    if (id < 0 || !std::isfinite(point.x()) || !std::isfinite(point.y()))
        return false;
    if (phase == Start ? active() : source != source_ || id != id_ || ms < time_)
        return false;
    if (phase == Start) {
        dragging_ = false;
        origin_ = point;
        if (routing_ != Raw && window()) {
            watched_ = window();
            watched_->installEventFilter(this);
        }
    } else if (routing_ != Raw && phase != Abort) {
        const auto delta = point - origin_;
        if (phase == End && source != External && window()
            && !window()->contentItem()->boundingRect().contains(mapToScene(point))) {
            phase = Abort;
        } else if (!dragging_ && delta.manhattanLength() > QGuiApplication::styleHints()->startDragDistance()) {
            const bool horizontal = std::abs(delta.x()) > std::abs(delta.y());
            if ((routing_ == Horizontal && !horizontal) || (routing_ == Vertical && horizontal)) {
                phase = Abort; // Leave the grab stealable by the enclosing Flickable.
            } else {
                dragging_ = true;
                setKeepMouseGrab(source == Mouse);
                setKeepTouchGrab(source == Touch);
            }
        } else if (!dragging_ && phase == End && source != External && !contains(point)) {
            phase = Abort;
        }
    }
    if (phase == End || phase == Abort) {
        if (watched_) {
            watched_->removeEventFilter(this);
            watched_.clear();
        }
        if (dragging_) {
            setKeepMouseGrab(false);
            setKeepTouchGrab(false);
        }
    }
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
    if (guard) {
        if (!active())
            dragging_ = false;
        emit sampleChanged();
    }
    return true;
}

bool MotionDriver::begin(QPointF p, quint64 ms, int id) { return accept(External, Start, p, ms, id); }
bool MotionDriver::update(QPointF p, quint64 ms, int id) { return accept(External, Move, p, ms, id); }
bool MotionDriver::release(QPointF p, quint64 ms, int id) { return accept(External, End, p, ms, id); }
bool MotionDriver::cancel(QPointF p, quint64 ms, int id) { return accept(External, Abort, p, ms, id); }

void MotionDriver::ungrab(Source source) {
    if (active() && source_ == source)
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
    if (routing_ != Raw && event->pointCount() > 1) {
        event->ignore();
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
