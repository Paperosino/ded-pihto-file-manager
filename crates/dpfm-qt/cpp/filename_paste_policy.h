#pragma once
#include <QtQml/qqmlregistration.h>
#include <QObject>
#include <QPointer>
#include <QString>
#include <memory>
#include <QtQuick/private/qquicktextinput_p.h>
namespace hics {
class FilenameClipboardReader;
// Opt-in policy for filename fields and bounded plain-text fields. Ordinary
// typing remains owned by Qt; only clipboard/PRIMARY routing changes.
class FilenamePastePolicy : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickTextInput* target READ target WRITE setTarget NOTIFY targetChanged)
    Q_PROPERTY(bool escaped READ escaped WRITE setEscaped)
    // Plain text mode keeps filename byte/escape limits out of generic fields
    // while sharing the same owned PRIMARY publisher and bounded async reader.
    Q_PROPERTY(bool plainText READ plainText WRITE setPlainText NOTIFY plainTextChanged)
    Q_PROPERTY(bool blocked READ blocked WRITE setBlocked)
    Q_PROPERTY(double inputRevision READ inputRevision WRITE setInputRevision)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool confirmationBlocked READ confirmationBlocked NOTIFY busyChanged)
    // Feedback state for plain-text fields. The existing signals stay the
    // transitive API; these read-only properties let inline status labels bind
    // without each dialog re-implementing the same bookkeeping.
    Q_PROPERTY(QString readError READ readError NOTIFY readErrorChanged)
    Q_PROPERTY(bool pasteRejected READ pasteRejected NOTIFY pasteRejectedChanged)
public:
    explicit FilenamePastePolicy(QObject* parent = nullptr);
    ~FilenamePastePolicy() override;
    bool busy() const { return m_busy; }
    bool confirmationBlocked() const { return m_busy || m_confirmationHold; }
    QString readError() const { return m_readError; }
    bool pasteRejected() const { return m_pasteRejected; }
    QQuickTextInput* target() const { return m_target; }
    void setTarget(QQuickTextInput* target);
    bool escaped() const { return m_escaped; }
    void setEscaped(bool value) { if (m_escaped != value) { m_escaped = value; invalidateScope(); } }
    bool plainText() const { return m_plainText; }
    void setPlainText(bool value) {
        if (m_plainText != value) {
            m_plainText = value;
            invalidateScope();
            emit plainTextChanged();
        }
    }
    bool blocked() const { return m_blocked; }
    void setBlocked(bool value) { if (m_blocked != value) { m_blocked = value; invalidateScope(); } }
    double inputRevision() const { return m_inputRevision; }
    void setInputRevision(double value) { if (m_inputRevision != value) { m_inputRevision = value; invalidateScope(); } }
    Q_INVOKABLE void invalidateScope();
    Q_INVOKABLE void copy();
    Q_INVOKABLE void cut();
    Q_INVOKABLE void paste(bool primary = false);
Q_SIGNALS:
    void targetChanged();
    void plainTextChanged();
    void busyChanged();
    void readFailed(const QString& errorCode);
    void adjusted(bool truncated);
    void rejected();
    void readErrorChanged();
    void pasteRejectedChanged();
protected:
    bool eventFilter(QObject*, QEvent*) override;
private:
    void setReadError(const QString& errorCode);
    void setPasteRejected(bool rejected);
    void rejectPaste();
    std::unique_ptr<FilenameClipboardReader> m_reader;
    bool m_busy = false;
    QPointer<QQuickTextInput> m_target;
    bool m_escaped = false;
    bool m_plainText = false;
    bool m_blocked = false;
    QString m_readError;
    bool m_pasteRejected = false;
    double m_inputRevision = 0;
    quint64 m_scopeEpoch = 0;
    quint64 m_editEpoch = 0;
    bool m_confirmationHold = false;
    quint64 m_confirmationGeneration = 0;
};
}
