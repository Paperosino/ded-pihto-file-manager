#include "clipboard_intent.h"
#include "preview_texture.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QThread>
#include <limits>
#include <typeinfo>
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
bool ClipboardIntentTracker::copyReportErrors(const QString& text) {
    if (text.isEmpty() || text.size() > 4 * 1024 * 1024 || text.toUtf8().size() > 4 * 1024 * 1024)
        return false;
    const auto ticket = begin();
    if (!ticket) return false;
    const auto receipt = latest();
    auto* mime = new QMimeData;
    mime->setText(text);
    publish(ticket, mime);
    return ownsPublished(receipt);
}
bool ClipboardIntentTracker::copyPreview(const QString& source) {
    std::unique_ptr<DeferredPreview> offer(preview_offer(source));
    if (!offer) return false;
    const auto ticket = begin();
    if (!ticket) return false;
    const auto receipt = latest();
    publish(ticket, offer.release());
    return ownsPublished(receipt);
}
void ClipboardIntentTracker::advance() {
    if (m_generation == std::numeric_limits<quint64>::max()) m_exhausted = true;
    else ++m_generation;
}
void ClipboardIntentTracker::notify() {
    if (m_revision != std::numeric_limits<quint64>::max()) ++m_revision;
    if (m_notificationQueued) return;
    m_notificationQueued = true;
    QMetaObject::invokeMethod(this,[this] { m_notificationQueued=false;emit changed(); },Qt::QueuedConnection);
}
quint64 ClipboardIntentTracker::begin() {
    Q_ASSERT(QThread::currentThread() == thread());
    if (m_intent) m_intent->status = ClipboardIntent::Failed;
    advance();
    if (m_exhausted) { notify();return 0; }
    m_intent = std::make_shared<ClipboardIntent>();
    m_intent->ticket = m_generation;
    notify();return m_generation;
}
void ClipboardIntentTracker::setCutUris(quint64 ticket, const QStringList& uris) {
    if (current(ticket)) {
        m_intent->cutUris = uris;
        m_intent->cutUriSet = QSet<QString>(uris.begin(), uris.end());
    }
}
QStringList ClipboardIntentTracker::cutUris() const {
    return ownsPublished(m_intent) ? m_intent->cutUris : QStringList{};
}
bool ClipboardIntentTracker::cancelCut() {
    const auto intent = m_intent;
    if (!ownsPublished(intent) || intent->cutUris.isEmpty() || !intent->snapshot) return false;
    // Reuse the exact encoded URI bytes, never round-trip through local paths or display names.
    auto* data = new QMimeData();
    constexpr const char* names[] = {"text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection", "text/plain"};
    for (size_t i = 0; i < intent->payload.size(); ++i) {
        if (!(intent->present & (1u << i))) continue;
        auto bytes = intent->payload[i];
        if (i == 1 && bytes.startsWith("cut\n")) bytes.replace(0, 3, "copy");
        if (i == 2) bytes = QByteArrayLiteral("0");
        data->setData(QString::fromLatin1(names[i]), bytes);
    }
    const auto ticket = begin();
    if (!ticket) { delete data;return true; }
    publish(ticket, data);
    return true;
}
bool ClipboardIntentTracker::consumeCut(const std::shared_ptr<const ClipboardIntent>& receipt) {
    if (!ownsPublished(receipt) || receipt->cutUris.isEmpty()) return false;
    // A committed move consumes these sources. Do not leave stale URI data available for repetition.
    const auto ticket = begin();
    const auto clearing = m_intent;
    QGuiApplication::clipboard()->clear();
    if (ticket && m_intent == clearing) clearing->status = ClipboardIntent::Failed;
    notify();
    return true;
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
    // Never invoke a delayed/foreign MIME provider. Snapshot only eager offers. DeferredFiles owns its immutable pages.
    if (data && typeid(*data) == typeid(QMimeData)) {
        constexpr const char* names[] = {"text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection", "text/plain"};
        qsizetype total = 0;
        for (size_t i = 0; i < intent->payload.size(); ++i) {
            const auto name = QString::fromLatin1(names[i]);
            if (!data->hasFormat(name)) continue;
            intent->present |= 1u << i;
            intent->payload[i] = data->data(name);
            total += intent->payload[i].size();
        }
        intent->snapshot = total <= 4 * 1024 * 1024;
        if (!intent->snapshot) for (auto& bytes : intent->payload) bytes.clear();
    }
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
