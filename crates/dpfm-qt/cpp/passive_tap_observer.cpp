#include "passive_tap_observer.h"
#include <QPointer>

namespace hics {
namespace {
bool isObservedMouseEvent(const QPointerEvent* event) {
    const auto type = event->type();
    return event->pointCount() == 1
        && (type == QEvent::MouseButtonPress || type == QEvent::MouseButtonRelease
            || type == QEvent::MouseMove || type == QEvent::MouseButtonDblClick);
}
}

bool PassiveTapObserver::wantsPointerEvent(QPointerEvent* event) {
    const bool observational = gesturePolicy() == DragThreshold && isObservedMouseEvent(event);
    const bool wasAccepted = observational && event->point(0).isAccepted();
    QPointer<PassiveTapObserver> self(this);
    const bool wants = QQuickTapHandler::wantsPointerEvent(event);
    if (!self)
        return false;
    // Qt 6.12 also accepts the mouse point during admission, before
    // handleEventPoint runs. Restore it at both stages without changing grabs.
    if (observational)
        event->point(0).setAccepted(wasAccepted);
    return wants;
}

void PassiveTapObserver::handleEventPoint(QPointerEvent* event, QEventPoint& point) {
    const bool observational = gesturePolicy() == DragThreshold && isObservedMouseEvent(event);
    const bool wasAccepted = point.isAccepted();
    QPointer<PassiveTapObserver> self(this);
    QQuickTapHandler::handleEventPoint(event, point);
    // In the tested Qt 6.12 overlay case, DragThreshold's passive mouse grab
    // still accepts the point and blocks a lower TextInput's press. Preserve the
    // incoming acceptance only for this observation path; touch and other
    // policies retain Qt's behavior. Existing acceptance is never cleared.
    // Signals from the base call may synchronously destroy this handler.
    if (self && observational)
        point.setAccepted(wasAccepted);
}
}
