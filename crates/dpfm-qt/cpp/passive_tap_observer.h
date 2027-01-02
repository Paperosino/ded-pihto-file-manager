#pragma once

// Version-matched Qt Quick private SDK dependency; no private fields or object
// layout are accessed. Register with the same Qt version and inherited revisions.
#include <QtQml/qqmlregistration.h>
#include <QtQuick/private/qquicktaphandler_p.h>

namespace hics {
// Opt-in observer for overlays above interactive items, not a general TapHandler
// replacement. All gesture recognition and grab management remain owned by Qt.
class PassiveTapObserver : public QQuickTapHandler {
    Q_OBJECT
    QML_ELEMENT
public:
    using QQuickTapHandler::QQuickTapHandler;

protected:
    bool wantsPointerEvent(QPointerEvent* event) override;
    void handleEventPoint(QPointerEvent* event, QEventPoint& point) override;
};
}
