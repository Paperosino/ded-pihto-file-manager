#include "menu_control.h"
#include <QtQuick/private/qquicktransition_p.h>

namespace hics {
MenuControl::MenuControl(QObject* parent) : QQuickMenu(parent) {}

void MenuControl::setVisible(bool visible) {
    // Qt 6.12 Menu rejects true while its exit is still visible, before reaching
    // Popup's interruption-aware guard. Bypass only that redundant Menu guard;
    // Popup cancels the exit and restores its normal enter/focus lifecycle.
    if (visible && isVisible() && exit() && exit()->running()) {
        QQuickPopup::setVisible(true);
        return;
    }
    QQuickMenu::setVisible(visible);
}
}
