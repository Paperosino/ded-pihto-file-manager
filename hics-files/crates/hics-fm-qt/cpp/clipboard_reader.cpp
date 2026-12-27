#include "clipboard_reader.h"
#include "clipboard_intent.h"
#include "hics-fm-qt/src/clipboard.cxx.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QThread>
#include <QPointer>
#include <QDebug>
#include <QTimer>
#include <QtConcurrent/QtConcurrentRun>
#include <wayland-client.h>
#include <algorithm>
#include <chrono>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <poll.h>
#include <unistd.h>

namespace hics {
namespace {
constexpr size_t byteLimit = 4 * 1024 * 1024;
constexpr auto transferMime = "application/vnd.portal.filetransfer";
constexpr const char* formats[] = {"text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection", "text/plain"};
struct ReadJob {
    std::array<int, 4> fds;
    bool portal;
    ReadJob(std::array<int, 4> descriptors, bool transfer) : fds(descriptors), portal(transfer) {}
    ReadJob(const ReadJob&) = delete;
    ~ReadJob() { for (int fd : fds) if (fd >= 0) ::close(fd); }
};
ClipboardReadResult decodeParts(const std::array<QByteArray,4>& parts, uint8_t present) {
    ClipboardReadResult result;
    try {
        auto slice = [](const auto& part) { return ::rust::Slice<const uint8_t>(reinterpret_cast<const uint8_t*>(part.constData()),static_cast<size_t>(part.size())); };
        const auto parsed = decode_file_clipboard(slice(parts[0]),slice(parts[1]),slice(parts[2]),slice(parts[3]),present);
        for (const auto& uri : parsed.uris) result.uris.append(QString::fromUtf8(uri.data(), static_cast<qsizetype>(uri.size())));
        result.cut = parsed.cut;
    } catch (const std::exception& error) {
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_CLIPBOARD") == 1) {
            for (size_t i=0;i<parts.size();++i)
                qWarning() << "private native clipboard format bytes" << i << parts[i].size();
        }
        result.error = QStringLiteral("Failed to read file clipboard: ") + QString::fromUtf8(error.what());
    }
    return result;
}
ClipboardReadResult receive(ReadJob& job, const std::atomic_bool& cancel, std::chrono::steady_clock::time_point deadline) {
    ClipboardReadResult result;
    auto fail = [&](const char* message) { result.error = QString::fromUtf8(message);return result; };
    auto invalidTransfer = [&] {
        result.error = WaylandClipboardReader::tr("The clipboard document transfer key is invalid.");
        return result;
    };
    std::array<QByteArray,4> parts;
    uint8_t present = 0;
    std::array<pollfd, 4> polling{};
    int remaining = 0;
    for (size_t i = 0; i < job.fds.size(); ++i) {
        const int fd = job.fds[i];
        if (fd >= 0) present |= 1u << i;
        polling[i] = {fd, POLLIN, 0};
        if (fd < 0) continue;
        const int flags = ::fcntl(fd, F_GETFL);
        if (flags < 0 || ::fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0)
            return fail("Failed to open clipboard channel.");
        ++remaining;
    }
    size_t total = 0;
    while (remaining) {
        if (cancel.load()) return fail("Clipboard read cancelled.");
        const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now()).count();
        if (left <= 0) return fail("The clipboard source timed out.");
        const int ready = ::poll(polling.data(), polling.size(), static_cast<int>(std::min<qint64>(left, 50)));
        if (ready < 0) {
            if (errno == EINTR) continue;
            return fail("Clipboard channel read error.");
        }
        for (size_t i = 0; i < polling.size(); ++i) {
            auto& item = polling[i];
            if (item.fd < 0 || !item.revents) continue;
            if (item.revents & (POLLNVAL | POLLERR)) return fail("Clipboard channel closed with error.");
            // One bounded chunk per ready FD; no busy loop on an untrusted producer.
            std::array<uint8_t, 16384> bytes;
            const auto count = ::read(item.fd, bytes.data(), bytes.size());
            if (count < 0) {
                if (errno == EAGAIN || errno == EINTR) continue;
                return fail("Clipboard data read error.");
            }
            if (!count) {
                ::close(job.fds[i]);job.fds[i] = -1;item.fd = -1;--remaining;continue;
            }
            if (job.portal && static_cast<size_t>(count) > 256 - total)
                return invalidTransfer();
            if (static_cast<size_t>(count) > byteLimit - total) return fail("Clipboard data exceeds the 4 MiB limit.");
            total += static_cast<size_t>(count);
            parts[i].append(reinterpret_cast<const char*>(bytes.data()),static_cast<qsizetype>(count));
        }
    }
    if (cancel.load()) return fail("Clipboard read cancelled.");
    if (job.portal) {
        if (present != 1 || parts[0].isEmpty()) return invalidTransfer();
        for (const auto c : parts[0])
            if (c < '!' || c > '~') return invalidTransfer();
        result.transferKey = QString::fromLatin1(parts[0]);
        return result;
    }
    return decodeParts(parts, present);
}
}
ClipboardPipeReader::ClipboardPipeReader(QObject* parent) : QObject(parent) {
    connect(&m_worker, &QFutureWatcher<ClipboardReadResult>::finished, this, [this] {
        auto future = m_worker.future();
        auto result = future.takeResult();
        const auto token = m_cancel;
        QPointer<ClipboardPipeReader> guard(this);
        m_busy = false;emit busyChanged();
        if (!guard || m_cancel != token) return; // A busyChanged handler can destroy/restart us.
        m_cancel.reset();
        if (token->load()) emit failed(tr("Clipboard reading was cancelled because the data or destination changed."));
        else if (!result.error.isEmpty()) emit failed(result.error);
        else if (!result.transferKey.isEmpty()) emit portalReady(result.transferKey);
        else emit ready(result.uris, result.cut);
    });
}
ClipboardPipeReader::~ClipboardPipeReader() { cancel(); }
void ClipboardPipeReader::cancel() { if (m_cancel) m_cancel->store(true); }
std::shared_ptr<const std::atomic_bool> ClipboardPipeReader::start(std::array<int, 4> descriptors, int timeoutMs, bool portal) {
    Q_ASSERT(QThread::currentThread() == thread());
    auto job = std::make_shared<ReadJob>(descriptors, portal);
    if (m_busy || timeoutMs < 1 || timeoutMs > 5000) return {};
    cancel();
    m_cancel = std::make_shared<std::atomic_bool>(false);
    m_busy = true;
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
    m_worker.setFuture(QtConcurrent::run([job, cancel = m_cancel, deadline]() mutable { auto result = receive(*job, *cancel, deadline);job.reset();return result; }));
    const auto token = m_cancel;
    emit busyChanged();
    return token;
}

bool ClipboardPipeReader::startSnapshot(const std::shared_ptr<const ClipboardIntent>& intent) {
    if (m_busy || !intent || !intent->snapshot) return false;
    m_cancel = std::make_shared<std::atomic_bool>(false);
    m_busy = true;
    m_worker.setFuture(QtConcurrent::run([intent] { return decodeParts(intent->payload, intent->present); }));
    emit busyChanged();
    return true;
}

struct WaylandClipboardReader::State {
    WaylandClipboardReader& owner;
    wl_display* display = nullptr; // borrowed; only Qt owns/dispatches selection devices
    wl_seat* seat = nullptr; // identity only, never dereferenced
    explicit State(WaylandClipboardReader& owner) : owner(owner) {}
    void updateSeat() {
#if QT_CONFIG(wayland)
        auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
        auto* current = native ? native->seat() : nullptr;
        if (current != seat) { owner.cancel();seat = current; }
#endif
    }
};
WaylandClipboardReader::WaylandClipboardReader(QObject* parent) : QObject(parent), m_state(std::make_unique<State>(*this)) {
    m_copyTimeout.setSingleShot(true);
    connect(&m_copyTimeout,&QTimer::timeout,this,[this] {
        if (m_waitingCopy) finish({},false,tr("The clipboard was not ready after 5 seconds. Try pasting again."));
    });
    connect(&ClipboardIntentTracker::instance(),&ClipboardIntentTracker::changed,this,&WaylandClipboardReader::checkCopy);
    connect(&m_barrier,&ClipboardBarrier::finished,this,[this](bool success) {
        if (!m_request) return;
        if (!success || m_request->load()) { finish({},false,tr("The clipboard request was cancelled or the source did not respond."));return; }
        const auto remaining = 5000 - m_elapsed.elapsed();
        if (remaining <= 0) { finish({},false,tr("The clipboard source timed out."));return; }
        receiveOffer(static_cast<int>(remaining));
    });
    connect(&m_reader,&ClipboardPipeReader::portalReady,this,[this](const QString& key) { finish({},false,{},key); });
    connect(&m_reader,&ClipboardPipeReader::ready,this,[this](const QStringList& uris,bool cut) { finish(uris,cut,{}); });
    connect(&m_reader,&ClipboardPipeReader::failed,this,[this](const QString& error) { finish({},false,error); });
    connect(qGuiApp, &QGuiApplication::focusWindowChanged, this, [this] { cancel();m_state->updateSeat(); });
    connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, this, &WaylandClipboardReader::clipboardChanged);
#if QT_CONFIG(wayland)
    auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!native) return;
    m_state->display = native->display();
    m_state->updateSeat();
#endif
}
WaylandClipboardReader::~WaylandClipboardReader() { cancel();m_state.reset(); }
void WaylandClipboardReader::cancel() {
    if (m_request) m_request->store(true);
    if (m_waitingCopy) {
        m_waitingCopy=false;m_copyTimeout.stop();
        const auto token = m_request;
        QMetaObject::invokeMethod(this,[this,token] {
            if (m_request == token) finish({},false,tr("Waiting for the copy was cancelled."));
        },Qt::QueuedConnection);
    }
    m_barrier.cancel();m_reader.cancel();
}
void WaylandClipboardReader::checkCopy() {
    if (!m_request) return;
    if (!m_copyIntent) {
        if (ClipboardIntentTracker::instance().latest() != m_copyBaseline) cancel();
        return;
    }
    if (m_copyIntent->status == ClipboardIntent::Failed) { cancel();return; }
    if (m_waitingCopy && m_copyIntent->status == ClipboardIntent::Published) {
        m_waitingCopy=false;m_copyTimeout.stop();
        startBarrier();
    }
}
bool WaylandClipboardReader::offersFiles() const {
    // Inspect advertised types only. Payload reads remain asynchronous and user initiated.
    const auto* mime = QGuiApplication::clipboard()->mimeData();
    return mime && (mime->hasFormat(transferMime) || mime->hasFormat("text/uri-list") || mime->hasFormat("x-special/gnome-copied-files"));
}
void WaylandClipboardReader::clipboardChanged() {
    emit offersFilesChanged();
    if (ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline)) return;
    // The barrier exists to collect these updates. Once capture starts, any change cancels it.
    if (!m_waitingCopy && !m_barrier.busy()) cancel();
}
void WaylandClipboardReader::finish(const QStringList& uris, bool cut, const QString& error, const QString& key) {
    if (!m_request) return;
    const auto token = m_request;
    if ((!m_foreignMime.isNull() && QGuiApplication::clipboard()->mimeData() != m_foreignMime.data())
        || (m_foreignRead && m_foreignMime.isNull())
        || (m_ownSnapshotRead && !ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline))
        || (m_copyBaselineLive && m_copyBaseline->status == ClipboardIntent::Failed)
        || ClipboardIntentTracker::instance().latest() != m_copyBaseline) token->store(true);
    const auto receipt = !token->load() && error.isEmpty() && cut && m_ownSnapshotRead
        ? m_copyBaseline : std::shared_ptr<const ClipboardIntent>{};
    m_request.reset();
    m_copyIntent.reset();m_copyBaseline.reset();m_waitingCopy=false;m_ownSnapshotRead=false;m_copyBaselineLive=false;m_foreignRead=false;m_foreignMime.clear();m_copyTimeout.stop();
    QPointer<WaylandClipboardReader> guard(this);
    emit busyChanged();
    if (!guard || m_readEpoch != token) return; // A handler may destroy us or begin a newer request.
    if (token->load()) emit failed(tr("Clipboard reading was cancelled because the data or destination changed."));
    else if (!error.isEmpty()) emit failed(error);
    else {
        if (receipt) {
            m_lastReadReceipt = QString::number(receipt->ticket);
            // Only the current exact intent can ever be consumed. Historical receipts
            // cannot become current again, even if a MIME allocation address is reused.
            m_receipts.clear();
            m_receipts.insert(m_lastReadReceipt, receipt);
            emit readReceiptChanged();
            if (!guard || m_readEpoch != token) return;
        }
        if (!key.isEmpty()) emit portalReady(key);
        else emit ready(uris,cut);
    }
}
bool WaylandClipboardReader::consumeCutReceipt(const QString& receipt) {
    const auto found = m_receipts.find(receipt);
    if (found == m_receipts.end()) return false;
    const auto intent = found.value();
    m_receipts.erase(found);
    return ClipboardIntentTracker::instance().consumeCut(intent);
}
bool WaylandClipboardReader::read() {
    Q_ASSERT(QThread::currentThread() == thread());
    if (busy() || m_reader.busy() || m_barrier.busy()) return false;
    m_state->updateSeat();
    if (!qGuiApp->focusWindow()) {
        emit failed(tr("The Wayland file clipboard is unavailable. Focus the window and try pasting again."));return false;
    }
    m_lastReadReceipt.clear();
    m_request = std::make_shared<std::atomic_bool>(false);
    m_readEpoch = m_request;
    m_elapsed.start();
    m_copyBaseline = ClipboardIntentTracker::instance().latest();
    // A historical failed publication is not the content of a new foreign read.
    // Only a transition from a live baseline to Failed invalidates this request.
    m_copyBaselineLive = m_copyBaseline && m_copyBaseline->status != ClipboardIntent::Failed;
    m_copyIntent = ClipboardIntentTracker::instance().pending();
    if (m_copyIntent) { m_waitingCopy=true;m_copyTimeout.start(5000); }
    else {
        const auto token = m_request;
        QMetaObject::invokeMethod(this,[this,token] { if (m_request == token) startBarrier(); },Qt::QueuedConnection);
    }
    const auto token = m_request;
    QPointer<WaylandClipboardReader> guard(this);
    emit readReceiptChanged();
    if (!guard || m_readEpoch != token) return true;
    emit busyChanged();
    return true;
}
void WaylandClipboardReader::startBarrier() {
    if (!m_request) return;
    if (ClipboardIntentTracker::instance().latest() != m_copyBaseline
        || (m_copyIntent && m_copyIntent->status == ClipboardIntent::Failed)) m_request->store(true);
    if (m_request->load() || !qGuiApp->focusWindow()) { finish({},false,tr("Waiting for clipboard data was cancelled."));return; }
    const auto remaining = 5000 - m_elapsed.elapsed();
    if (remaining <= 0) { finish({},false,tr("The clipboard source timed out."));return; }
    // No compositor offer exists on non-Wayland platforms. Only our own
    // immutable snapshot can be consumed there, never foreign MIME data.
    if (!m_state->display) {
        if (ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline) && m_copyBaseline->snapshot)
            receiveOffer(static_cast<int>(remaining));
        else
            finish({},false,tr("The Wayland file clipboard is unavailable. Focus the window and try pasting again."));
        return;
    }
    // Collect Qt selection notifications before capturing the exact foreign MIME identity.
    if (!m_barrier.start(m_state->display,static_cast<int>(remaining))) finish({},false,tr("Could not request the current clipboard contents."));
}
void WaylandClipboardReader::receiveOffer(int timeoutMs) {
    // Self-paste has an immutable eager snapshot; this never substitutes for
    // a transfer from a foreign owner.
    if (ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline) && m_copyBaseline->snapshot) {
        m_ownSnapshotRead = true;
        if (!m_reader.startSnapshot(m_copyBaseline)) finish({},false,tr("Could not start reading the clipboard."));
        return;
    }
    // This function is provided by the versioned private Qt runtime patch. Stock
    // Qt cannot expose its selected offer safely; never create a competing device.
    using Receive = bool (*)(const QMimeData*, const char*, int);
    const auto receive = reinterpret_cast<Receive>(QGuiApplication::platformFunction(
        QByteArrayLiteral("hics_wayland_clipboard_receive_v1")));
    if (!receive) {
        finish({},false,tr("External file paste requires a runtime with native clipboard support."));return;
    }
    if (!qGuiApp->focusWindow()) {
        finish({},false,tr("Focus the window and try pasting again."));return;
    }
    m_foreignRead = true;
    m_foreignMime = QGuiApplication::clipboard()->mimeData();
    if (!m_foreignMime) { finish({},false,tr("The clipboard is empty or has changed."));return; }
    // Metadata only. No QMimeData::data()/retrieveData in the GUI thread.
    const auto types = m_foreignMime->formats();
    // Never downgrade a portal token to a parallel path/text representation.
    const bool portal = types.contains(QString::fromLatin1(transferMime));
    if (!portal && types.contains(QStringLiteral("application/vnd.portal.files"))) {
        finish({},false,tr("Document portal transfer is unavailable."));return;
    }
    std::array<int, 4> readFds{-1,-1,-1,-1}, writeFds{-1,-1,-1,-1};
    const bool structured = types.contains(QString::fromLatin1(formats[0])) || types.contains(QString::fromLatin1(formats[1]));
    for (size_t i = 0; i < readFds.size(); ++i) {
        if (portal && i != 0) continue;
        const auto type = portal ? QString::fromLatin1(transferMime) : i == 3 && types.contains(QStringLiteral("text/plain;charset=utf-8")) ? QStringLiteral("text/plain;charset=utf-8") : QString::fromLatin1(formats[i]);
        if ((i == 3 && structured) || !types.contains(type)) continue;
        int fds[2];
        if (::pipe2(fds, O_CLOEXEC) < 0) {
            for (int fd : readFds) if (fd >= 0) ::close(fd);
            for (int fd : writeFds) if (fd >= 0) ::close(fd);
            finish({},false,tr("Could not create the clipboard pipe."));return;
        }
        readFds[i] = fds[0];writeFds[i] = fds[1];
    }
    // Start draining before any source can write, including Qt's own synchronous sender.
    QPointer<WaylandClipboardReader> guard(this);
    const auto token = m_reader.start(readFds,timeoutMs,portal);
    if (!guard || !token) {
        for (int fd : writeFds) if (fd >= 0) ::close(fd);
        if (guard) finish({},false,tr("Could not start reading the clipboard."));
        return;
    }
    if (!m_reader.isCurrent(token)) { for (int fd : writeFds) if (fd >= 0) ::close(fd);return; }
    if (!m_foreignMime || QGuiApplication::clipboard()->mimeData() != m_foreignMime.data() || !qGuiApp->focusWindow()) {
        cancel();for (int fd : writeFds) if (fd >= 0) ::close(fd);return;
    }
    for (size_t i = 0; i < writeFds.size(); ++i) {
        if (writeFds[i] < 0) continue;
        const auto* type = portal ? transferMime : i == 3 && types.contains(QStringLiteral("text/plain;charset=utf-8")) ? "text/plain;charset=utf-8" : formats[i];
        const bool accepted = receive(m_foreignMime.data(), type, writeFds[i]);
        ::close(writeFds[i]);writeFds[i] = -1;
        if (!accepted) {
            cancel();
            for (int fd : writeFds) if (fd >= 0) ::close(fd);
            return;
        }
    }
    wl_display_flush(m_state->display);

}
}
