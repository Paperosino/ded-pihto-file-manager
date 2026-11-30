#include "passive_tap_observer.h"
#include <QPointer>

namespace hics {
void PassiveTapObserver::handleEventPoint(QPointerEvent* event, QEventPoint& point) {
    const auto type = event->type();
    const bool observational = gesturePolicy() == DragThreshold
        && (type == QEvent::MouseButtonPress || type == QEvent::MouseButtonRelease
            || type == QEvent::MouseMove || type == QEvent::MouseButtonDblClick);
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
