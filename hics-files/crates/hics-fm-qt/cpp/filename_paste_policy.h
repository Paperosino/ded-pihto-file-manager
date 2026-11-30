#pragma once
#include <QObject>
#include <QPointer>
#include <QtQuick/private/qquicktextinput_p.h>
namespace hics {
// Opt-in policy for filename fields only. Ordinary typing remains owned by Qt.
class FilenamePastePolicy : public QObject {
    Q_OBJECT
    Q_PROPERTY(QQuickTextInput* target READ target WRITE setTarget NOTIFY targetChanged)
    Q_PROPERTY(bool escaped MEMBER m_escaped)
    Q_PROPERTY(bool blocked MEMBER m_blocked)
public:
    using QObject::QObject;
    QQuickTextInput* target() const { return m_target; }
    void setTarget(QQuickTextInput* target);
    Q_INVOKABLE void paste(bool primary = false);
Q_SIGNALS:
    void targetChanged();
    void adjusted(bool truncated);
    void rejected();
protected:
    bool eventFilter(QObject*, QEvent*) override;
private:
    QPointer<QQuickTextInput> m_target;
    bool m_escaped = false;
    bool m_blocked = false;
};
}
