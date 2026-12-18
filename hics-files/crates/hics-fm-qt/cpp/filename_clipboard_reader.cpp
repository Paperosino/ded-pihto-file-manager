#include "filename_clipboard_reader.h"
#include "clipboard_intent.h"
#include <QGuiApplication>
#include <QStringDecoder>
#include <QtConcurrent/QtConcurrentRun>
#include <fcntl.h>
#include <unistd.h>
#include <wayland-client.h>
#include <algorithm>
#include <cerrno>

namespace hics {
namespace {
struct OwnedTextSnapshot { QString prefix; bool truncated; };
class OwnedTextMimeData final : public QMimeData {
public:
    explicit OwnedTextMimeData(const QString& text)
        : snapshot(std::make_shared<const OwnedTextSnapshot>(OwnedTextSnapshot{
              text.left(FilenameClipboardStream::prefixLimit),
              text.size() > static_cast<qsizetype>(FilenameClipboardStream::prefixLimit)})) {
        setText(text);
    }
    const std::shared_ptr<const OwnedTextSnapshot> snapshot;
};
}
void FilenameClipboardReader::publishText(const QString& text, bool primary) {
    QGuiApplication::clipboard()->setMimeData(new OwnedTextMimeData(text),
        primary ? QClipboard::Selection : QClipboard::Clipboard);
}
FilenameClipboardReader::FilenameClipboardReader(QObject* parent) : QObject(parent) {
    m_timeout.setSingleShot(true);
    connect(&m_timeout, &QTimer::timeout, this, [this] { finish({}, false, QStringLiteral("clipboard-timeout")); });
    connect(&m_barrier, &ClipboardBarrier::finished, this, [this](bool success) {
        if (!m_request) return;
        if (m_barrierRequest != m_request) { begin();return; }
        m_barrierRequest.reset();
        if (!success) { finish({}, false, QStringLiteral("clipboard-timeout"));return; }
        receiveOffer();
    });
    connect(&m_worker, &QFutureWatcher<FilenameClipboardStream::Result>::finished, this, [this] {
        const auto result = m_worker.future().takeResult();
        const auto token = m_workerRequest;
        m_workerActive = false;
        m_stream.reset();
        m_workerRequest.reset();
        if (!m_request) return;
        if (token != m_request) { begin();return; }
        if (!result.error.empty()) { finish({}, false, QString::fromStdString(result.error));return; }
        // A truncated final UTF-8 scalar is withheld by the streaming decoder.
        // Invalid complete input is never silently replaced in a filename.
        QStringDecoder decoder(QStringDecoder::Utf8, result.truncated ? QStringConverter::Flag::Default : QStringConverter::Flag::Stateless);
        const QString text = decoder.decode(QByteArrayView(result.prefix.data(), static_cast<qsizetype>(result.prefix.size())));
        if (decoder.hasError()) { finish({}, false, QStringLiteral("clipboard-encoding"));return; }
        finish(text, result.truncated, {});
    });
    connect(QGuiApplication::clipboard(), &QClipboard::changed, this, [this](QClipboard::Mode mode) {
        if (m_request && m_captured && mode == m_mode) {
            if (m_stream) m_stream->cancel();
            finish({}, false, QStringLiteral("clipboard-changed"));
        }
    });
    connect(qGuiApp, &QGuiApplication::focusWindowChanged, this, [this] {
        if (m_request) {
            if (m_stream) m_stream->cancel();
            finish({}, false, QStringLiteral("clipboard-focus"));
        }
    });
#if QT_CONFIG(wayland)
    if (auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>()) {
        m_display = native->display();
    }
#endif
}
FilenameClipboardReader::~FilenameClipboardReader() { cancel(); }
void FilenameClipboardReader::cancel() {
    if (m_request) m_request->store(true);
    m_request.reset();
    m_completion = {};
    m_timeout.stop();
    m_source.clear();
    m_captured = false;
    if (m_stream) m_stream->cancel();
    m_barrier.cancel();
}
void FilenameClipboardReader::read(bool primary, Completion completion) {
    cancel();
    m_mode = primary ? QClipboard::Selection : QClipboard::Clipboard;
    m_completion = std::move(completion);
    m_request = std::make_shared<std::atomic_bool>(false);
    m_elapsed.start();
    m_timeout.start(5000);
    // Freeze Qt's exact selection at command admission. The barrier can update
    // Qt's event queue, but can never substitute a newer offer into this intent.
    m_source = QGuiApplication::clipboard()->mimeData(m_mode);
    m_captured = true;
    begin();
}
void FilenameClipboardReader::begin() {
    if (!m_request || m_workerActive || m_barrier.busy()) return;
    if (m_elapsed.elapsed() >= 5000) { finish({}, false, QStringLiteral("clipboard-timeout"));return; }
    if (!m_source || QGuiApplication::clipboard()->mimeData(m_mode) != m_source.data()) {
        finish({}, false, QStringLiteral("clipboard-changed"));return;
    }
    // This final private class is created only by publishText. For Clipboard,
    // arbitrary concrete QMimeData and ownsClipboard() alone are deliberately
    // not trusted; Selection follows the same exact immutable publication rule.
    if (const auto* owned = dynamic_cast<const OwnedTextMimeData*>(m_source.data())) {
        m_captured = true;
        const auto token = m_request;
        const auto snapshot = owned->snapshot;
        QMetaObject::invokeMethod(this, [this, token, snapshot] {
            if (m_request == token) finish(snapshot->prefix, snapshot->truncated, {});
        }, Qt::QueuedConnection);
        return;
    }
    // Only the tracker proves this concrete eager publication belongs to us.
    auto& tracker = ClipboardIntentTracker::instance();
    const auto intent = tracker.latest();
    if (m_mode == QClipboard::Clipboard && tracker.ownsPublished(intent) && intent->snapshot) {
        m_source = QGuiApplication::clipboard()->mimeData(m_mode);
        m_captured = true;
        const auto token = m_request;
        QMetaObject::invokeMethod(this, [this, token, intent] {
            if (m_request != token) return;
            if (!ClipboardIntentTracker::instance().ownsPublished(intent)) { finish({}, false, QStringLiteral("clipboard-changed"));return; }
            if (!(intent->present & (1u << 3))) { finish({}, false, QStringLiteral("clipboard-no-text"));return; }
            const auto& bytes = intent->payload[3];
            QStringDecoder decoder(QStringDecoder::Utf8, bytes.size() > static_cast<qsizetype>(FilenameClipboardStream::prefixLimit) ? QStringConverter::Flag::Default : QStringConverter::Flag::Stateless);
            const QString text = decoder.decode(QByteArrayView(bytes.constData(), std::min<qsizetype>(bytes.size(), FilenameClipboardStream::prefixLimit)));
            if (decoder.hasError()) { finish({}, false, QStringLiteral("clipboard-encoding"));return; }
            finish(text, bytes.size() > static_cast<qsizetype>(FilenameClipboardStream::prefixLimit), {});
        }, Qt::QueuedConnection);
        return;
    }
    if (!m_display) { finish({}, false, QStringLiteral("clipboard-native-unavailable"));return; }
    auto* clipboard = QGuiApplication::clipboard();
    // Reject our unknown lazy providers without invoking their virtual metadata
    // or payload methods. Ownership is used for refusal, never as provenance.
    if (m_mode == QClipboard::Selection ? clipboard->ownsSelection() : clipboard->ownsClipboard()) {
        finish({}, false, QStringLiteral("clipboard-untrusted-provider"));return;
    }
#if QT_CONFIG(wayland)
    const auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    m_seat = native ? native->seat() : nullptr;
#endif
    if (!m_seat || !qGuiApp->focusWindow()) { finish({}, false, QStringLiteral("clipboard-focus"));return; }
    const auto remaining = 5000 - m_elapsed.elapsed();
    m_barrierRequest = m_request;
    if (!m_barrier.start(m_display, static_cast<int>(remaining)))
        finish({}, false, QStringLiteral("clipboard-channel"));
}
void FilenameClipboardReader::receiveOffer() {
    if (!m_request) return;
    if (m_elapsed.elapsed() >= 5000) { finish({}, false, QStringLiteral("clipboard-timeout"));return; }
#if QT_CONFIG(wayland)
    const auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!native || native->seat() != m_seat) { finish({}, false, QStringLiteral("clipboard-changed"));return; }
#endif
    if (!m_source || QGuiApplication::clipboard()->mimeData(m_mode) != m_source.data()) { finish({}, false, QStringLiteral("clipboard-no-text"));return; }
    const auto types = m_source->formats(); // metadata only, never data()/text()
    const auto mime = types.contains(QStringLiteral("text/plain;charset=utf-8"))
        ? QByteArrayLiteral("text/plain;charset=utf-8") : QByteArrayLiteral("text/plain");
    if (!types.contains(QString::fromLatin1(mime))) { finish({}, false, QStringLiteral("clipboard-no-text"));return; }
    using ReceiveV2 = bool (*)(const QMimeData*, const char*, int, int);
    using ReceiveV1 = bool (*)(const QMimeData*, const char*, int);
    const auto v2 = reinterpret_cast<ReceiveV2>(QGuiApplication::platformFunction(QByteArrayLiteral("hics_wayland_clipboard_receive_v2")));
    const auto v1 = reinterpret_cast<ReceiveV1>(QGuiApplication::platformFunction(QByteArrayLiteral("hics_wayland_clipboard_receive_v1")));
    if (!v2 && (m_mode != QClipboard::Clipboard || !v1)) {
        finish({}, false, QStringLiteral("clipboard-native-unavailable"));return;
    }
    int fds[2];
    if (::pipe2(fds, O_CLOEXEC) < 0) { finish({}, false, QStringLiteral("clipboard-channel"));return; }
    m_stream = std::make_shared<FilenameClipboardStream>(fds[0]);
    m_workerRequest = m_request;
    m_workerActive = true;
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(5000 - m_elapsed.elapsed());
    m_worker.setFuture(QtConcurrent::run([stream = m_stream, deadline] { return stream->read(deadline); }));
    const bool accepted = v2 ? v2(m_source, mime.constData(), fds[1], static_cast<int>(m_mode))
                             : v1(m_source, mime.constData(), fds[1]);
    ::close(fds[1]);
    if (!accepted) { m_stream->cancel();finish({}, false, QStringLiteral("clipboard-changed"));return; }
    if (wl_display_flush(m_display) < 0 && errno != EAGAIN) {
        m_stream->cancel();finish({}, false, QStringLiteral("clipboard-channel"));
    }
}
void FilenameClipboardReader::finish(QString text, bool truncated, QString error) {
    if (!m_request) return;
    if (m_captured && (!m_source || QGuiApplication::clipboard()->mimeData(m_mode) != m_source.data())) {
        text.clear();truncated = false;error = QStringLiteral("clipboard-changed");
    }
    if (error.isEmpty() && m_elapsed.elapsed() >= 5000) { text.clear();truncated = false;error = QStringLiteral("clipboard-timeout"); }
    m_timeout.stop();
    if (m_stream) m_stream->cancel();
    m_barrier.cancel();
    auto completion = std::move(m_completion);
    m_request.reset();
    m_source.clear();
    m_captured = false;
    if (completion) completion(std::move(text), truncated, std::move(error));
}
}
