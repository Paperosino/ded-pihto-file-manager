#include "menu_control.h"
#include <QtQuick/private/qquicktransition_p.h>

namespace hics {
MenuControl::MenuControl(QObject* parent) : QQuickMenu(parent) {}

QQuickItem* MenuControl::exitFocusTarget() const { return m_exitFocusTarget.data(); }

void MenuControl::setExitFocusTarget(QQuickItem* target) {
    if (m_exitFocusTarget == target) return;
    m_exitFocusTarget = target;
    emit exitFocusTargetChanged();
}

void MenuControl::setVisible(bool visible) {
    // Hand focus off before Qt records its late exit-transition restoration.
    // An unrelated newer focus owner is never replaced by this opt-in path.
    if (!visible && hasActiveFocus()) {
        auto* target = m_exitFocusTarget.data();
        auto* popup = popupItem();
        if (target && target->isVisible() && target->isEnabled() && target->window() == window()
                && popup && target != popup && !popup->isAncestorOf(target)) {
            QPointer<MenuControl> self(this);
            target->forceActiveFocus(Qt::PopupFocusReason);
            if (!self) return;
        }
    }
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
