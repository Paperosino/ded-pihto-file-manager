#include "clipboard_intent.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QThread>
#include <limits>
namespace hics {
ClipboardIntentTracker& ClipboardIntentTracker::instance() {
    static auto* tracker = new ClipboardIntentTracker(qGuiApp);
    return *tracker;
}
ClipboardIntentTracker::ClipboardIntentTracker(QObject* parent) : QObject(parent) {
    connect(QGuiApplication::clipboard(),&QClipboard::dataChanged,this,[this] {
        // Wayland may acknowledge ownership after setMimeData has returned. A live exact
        // MIME object denotes unchanged own contents; QPointer also prevents address reuse.
        if (!m_publishing && m_ownedMime && QGuiApplication::clipboard()->mimeData() == m_ownedMime.data()) return;
        advance();
        if (!m_publishing && m_intent) m_intent->status = ClipboardIntent::Failed;
        notify();
    });
}
void ClipboardIntentTracker::advance() {
    if (m_generation == std::numeric_limits<quint64>::max()) m_exhausted = true;
    else ++m_generation;
}
void ClipboardIntentTracker::notify() {
    if (m_notificationQueued) return;
    m_notificationQueued = true;
    QMetaObject::invokeMethod(this,[this] { m_notificationQueued=false;emit changed(); },Qt::QueuedConnection);
}
quint64 ClipboardIntentTracker::begin() {
    Q_ASSERT(QThread::currentThread() == thread());
    if (m_intent) m_intent->status = ClipboardIntent::Failed;
    advance();
    if (m_exhausted) { notify();return 0; }
    m_intent = std::make_shared<ClipboardIntent>(ClipboardIntent{m_generation});
    notify();return m_generation;
}
bool ClipboardIntentTracker::current(quint64 ticket) const {
    return ticket && !m_exhausted && ticket == m_generation && m_intent
        && m_intent->ticket == ticket && m_intent->status == ClipboardIntent::Preparing;
}
std::shared_ptr<const ClipboardIntent> ClipboardIntentTracker::pending() const {
    return m_intent && m_intent->status == ClipboardIntent::Preparing ? m_intent : nullptr;
}
bool ClipboardIntentTracker::ownsPublished(const std::shared_ptr<const ClipboardIntent>& intent) const {
    return intent && intent == m_intent && intent->status == ClipboardIntent::Published
        && m_ownedMime && QGuiApplication::clipboard()->mimeData() == m_ownedMime.data();
}
void ClipboardIntentTracker::fail(quint64 ticket) {
    if (m_intent && m_intent->ticket == ticket) { m_intent->status=ClipboardIntent::Failed;notify(); }
}
void ClipboardIntentTracker::publish(quint64 ticket, QMimeData* data) {
    Q_ASSERT(QThread::currentThread() == thread());
    if (!current(ticket)) { delete data;return; }
    const auto intent = m_intent;
    const auto previous = m_publishing;
    m_publishing = ticket;
    m_ownedMime = data;
    QGuiApplication::clipboard()->setMimeData(data);
    m_publishing = previous;
    // Nested replacement / a newer copy from dataChanged is not our successful publication.
    if (intent->status == ClipboardIntent::Preparing) {
        intent->status = !m_exhausted && ticket < std::numeric_limits<quint64>::max()
            && m_generation == ticket + 1 && m_intent == intent && m_ownedMime == data
            ? ClipboardIntent::Published : ClipboardIntent::Failed;
    }
    notify();
}
}
