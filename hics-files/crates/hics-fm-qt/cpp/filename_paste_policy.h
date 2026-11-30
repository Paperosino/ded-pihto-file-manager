#pragma once
#include <QObject>
#include <QPointer>
#include <QtQuick/private/qquicktextinput_p.h>
namespace hics {
// Opt-in policy for filename fields only. Ordinary typing remains owned by Qt.
class FilenamePastePolicy : public QObject {
    Q_OBJECT
    Q_PROPERTY(QQuickTextInput* target READ target WRITE setTarget NOTIFY targetChanged)
    Q_PROPERTY(bool escaped READ escaped WRITE setEscaped)
    Q_PROPERTY(bool blocked READ blocked WRITE setBlocked)
    Q_PROPERTY(double inputRevision READ inputRevision WRITE setInputRevision)
public:
    using QObject::QObject;
    QQuickTextInput* target() const { return m_target; }
    void setTarget(QQuickTextInput* target);
    bool escaped() const { return m_escaped; }
    void setEscaped(bool value) { if (m_escaped != value) { m_escaped = value; invalidateScope(); } }
    bool blocked() const { return m_blocked; }
    void setBlocked(bool value) { if (m_blocked != value) { m_blocked = value; invalidateScope(); } }
    double inputRevision() const { return m_inputRevision; }
    void setInputRevision(double value) { if (m_inputRevision != value) { m_inputRevision = value; invalidateScope(); } }
    Q_INVOKABLE void invalidateScope() { ++m_scopeEpoch; }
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
    double m_inputRevision = 0;
    quint64 m_scopeEpoch = 0;
    quint64 m_editEpoch = 0;
};
}
