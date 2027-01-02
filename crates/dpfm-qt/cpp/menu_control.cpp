#include "menu_control.h"
#include <QKeyEvent>
#include <QTextBoundaryFinder>
#include <QtQuick/private/qquicktransition_p.h>

namespace hics {
MenuControl::MenuControl(QObject* parent) : QQuickMenu(parent) {
    connect(this,&QQuickPopup::closed,this,[this] { updateSearch({}); });
}

void MenuControl::updateSearch(const QString& text) {
    if (m_search == text) return;
    m_search = text;
    emit searchTextChanged();
}

void MenuControl::keyPressEvent(QKeyEvent* event) {
    const auto key = event->key();
    if (!m_search.isEmpty() && (key == Qt::Key_Escape || key == Qt::Key_Backspace)) {
        event->accept();
        if (key == Qt::Key_Escape) {
            updateSearch({});
        } else {
            QTextBoundaryFinder graphemes(QTextBoundaryFinder::Grapheme, m_search);
            graphemes.toEnd();
            updateSearch(m_search.left(graphemes.toPreviousBoundary()));
        }
        return;
    }
    if (key == Qt::Key_Home || key == Qt::Key_End) {
        for (int pos=0; pos<count(); ++pos) {
            const int i=key == Qt::Key_Home ? pos : count()-pos-1;
            auto* item = itemAt(i);
            if (!item || !item->isVisible() || !item->isEnabled() || item->property("text").toString().isEmpty()) continue;
            event->accept();
            setCurrentIndex(i);
            item->forceActiveFocus(Qt::TabFocusReason);
            return;
        }
    }
    const QString input=event->text();
    if (!(event->modifiers() & (Qt::MetaModifier | Qt::ControlModifier | Qt::AltModifier))
        && !input.isEmpty() && input.front().isPrint() && (key != Qt::Key_Space || !m_search.isEmpty())) {
        event->accept();
        if (m_search.size()+input.size()<=128) updateSearch(m_search+input);
        return;
    }
    QQuickMenu::keyPressEvent(event);
}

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
