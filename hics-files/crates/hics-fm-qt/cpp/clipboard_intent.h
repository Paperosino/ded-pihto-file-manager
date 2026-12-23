#pragma once
#include <QObject>
#include <QMimeData>
#include <QPointer>
#include <QStringList>
#include <QSet>
#include <memory>
#include <array>
namespace hics {
// GUI-thread-only publication receipt. A pending reader holds this exact intent, not a counter snapshot.
struct ClipboardIntent {
    enum Status { Preparing, Published, Failed };
    quint64 ticket;
    // Captured before publication, only from a concrete eager QMimeData.
    std::array<QByteArray, 4> payload;
    uint8_t present = 0;
    bool snapshot = false;
    Status status = Preparing;
    QStringList cutUris;
    QSet<QString> cutUriSet;
};
class ClipboardIntentTracker final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QStringList cutUris READ cutUris NOTIFY changed)
    Q_PROPERTY(bool active READ active NOTIFY changed)
    Q_PROPERTY(quint64 revision READ revision NOTIFY changed)
public:
    static ClipboardIntentTracker& instance();
    quint64 begin();
    void setCutUris(quint64 ticket, const QStringList& uris);
    QStringList cutUris() const;
    bool active() const { return !cutUris().isEmpty(); }
    quint64 revision() const { return m_revision; }
    Q_INVOKABLE bool isCut(const QString& uri) const { return ownsPublished(m_intent) && m_intent->cutUriSet.contains(uri); }
    Q_INVOKABLE bool copyPreview(const QString& source);
    Q_INVOKABLE bool cancelCut();
    Q_INVOKABLE bool copyReportErrors(const QString& text);
    bool consumeCut(const std::shared_ptr<const ClipboardIntent>& receipt);
    bool current(quint64 ticket) const;
    void fail(quint64 ticket);
    void publish(quint64 ticket, QMimeData* data); // always consumes data
    std::shared_ptr<const ClipboardIntent> pending() const;
    std::shared_ptr<const ClipboardIntent> latest() const { return m_intent; }
    bool ownsPublished(const std::shared_ptr<const ClipboardIntent>& intent) const;
signals:
    void changed();
private:
    explicit ClipboardIntentTracker(QObject* parent);
    void notify();
    void advance();
    quint64 m_generation = 0, m_publishing = 0, m_revision = 0;
    bool m_exhausted = false, m_notificationQueued = false;
    std::shared_ptr<ClipboardIntent> m_intent;
    QPointer<QMimeData> m_ownedMime;
};
}
