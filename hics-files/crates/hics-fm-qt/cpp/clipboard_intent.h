#pragma once
#include <QObject>
#include <QMimeData>
#include <QPointer>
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
};
class ClipboardIntentTracker final : public QObject {
    Q_OBJECT
public:
    static ClipboardIntentTracker& instance();
    quint64 begin();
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
    quint64 m_generation = 0, m_publishing = 0;
    bool m_exhausted = false, m_notificationQueued = false;
    std::shared_ptr<ClipboardIntent> m_intent;
    QPointer<QMimeData> m_ownedMime;
};
}
