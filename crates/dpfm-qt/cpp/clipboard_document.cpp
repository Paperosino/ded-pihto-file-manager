#include "clipboard_reader.h"
#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QStringConverter>
#include <QtConcurrent/QtConcurrentRun>
#include <wayland-client.h>
#include <fcntl.h>
#include <unistd.h>

namespace hics {
namespace {
constexpr size_t limit = 32 * 1024 * 1024;
struct Snapshot {
    QString state;
    QByteArray bytes;
};
Snapshot readDocument(const std::shared_ptr<FilenameClipboardStream>& pipe,
                      std::chrono::steady_clock::time_point deadline, bool image) {
    auto result = pipe->read(deadline);
    if (!result.error.empty() || result.prefix.empty())
        return {QStringLiteral("unavailable"), {}};
    if (result.truncated)
        return {QStringLiteral("large"), {}};
    auto data = QByteArray::fromStdString(result.prefix);
    // Keep the original PNG stream. Do not run image decoders in the UI process.
    if (image) {
        if (!data.startsWith(QByteArray::fromHex("89504e470d0a1a0a0000000d49484452")) ||
            !data.endsWith(QByteArray::fromHex("0000000049454e44ae426082")))
            return {QStringLiteral("invalid"), {}};
    } else if (!data.isValidUtf8()) {
        return {QStringLiteral("invalid"), {}};
    }
    return {image ? QStringLiteral("png") : QStringLiteral("text"), std::move(data)};
}
}

ClipboardDocument::ClipboardDocument(QObject* parent) : QObject(parent) {
    connect(&m_sync, &ClipboardBarrier::finished, this, [this](bool ok) {
        if (!ok) reject(QStringLiteral("unavailable"));
        else receive();
    });
    connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, this, [this] {
        if (m_state == QStringLiteral("reading")) reject(QStringLiteral("changed"));
        // Once captured, the editor only ever saves the frozen data.
    });
}
ClipboardDocument::~ClipboardDocument() {
    if (m_pipe) m_pipe->cancel();
}
void ClipboardDocument::clear() { reject({}); }
void ClipboardDocument::reject(const QString& state) {
    m_sync.cancel();
    if (m_pipe) m_pipe->cancel();
    m_pipe.reset();
    m_offer.clear();
    m_data.clear();
    m_state = state;
    emit stateChanged();
}
void ClipboardDocument::capture() {
    if (m_state == QStringLiteral("reading")) return;
    m_data.clear();
    m_elapsed.start();
#if QT_CONFIG(wayland)
    auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (native && native->display() && qGuiApp->focusWindow()) {
        m_offer = QGuiApplication::clipboard()->mimeData();
        if (m_offer && m_sync.start(native->display())) {
            m_state = QStringLiteral("reading");
            emit stateChanged();
            return;
        }
    }
#endif
    reject(QStringLiteral("unavailable"));
}
void ClipboardDocument::receive() {
#if QT_CONFIG(wayland)
    auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!native || !qGuiApp->focusWindow() || !m_offer ||
        QGuiApplication::clipboard()->mimeData() != m_offer.data())
        return reject(QStringLiteral("changed"));
    const auto formats = m_offer->formats();
    const bool image = formats.contains(QStringLiteral("image/png"));
    const QByteArray mime = image ? QByteArrayLiteral("image/png") :
        formats.contains(QStringLiteral("text/plain;charset=utf-8")) ?
            QByteArrayLiteral("text/plain;charset=utf-8") : QByteArrayLiteral("text/plain");
    if (!formats.contains(QString::fromLatin1(mime)))
        return reject(QStringLiteral("invalid"));
    using Receive = bool (*)(const QMimeData*, const char*, int, int);
    const auto send = reinterpret_cast<Receive>(QGuiApplication::platformFunction(
        QByteArrayLiteral("hics_wayland_clipboard_receive_v2")));
    if (!send) return reject(QStringLiteral("runtime"));
    int fds[2];
    if (::pipe2(fds, O_CLOEXEC) != 0) return reject(QStringLiteral("unavailable"));
    auto pipe = std::make_shared<FilenameClipboardStream>(fds[0], limit);
    const bool accepted = send(m_offer.data(), mime.constData(), fds[1], int(QClipboard::Clipboard));
    ::close(fds[1]);
    if (!accepted || m_state != QStringLiteral("reading"))
        return reject(QStringLiteral("changed"));
    if (wl_display_flush(native->display()) < 0 && errno != EAGAIN)
        return reject(QStringLiteral("unavailable"));
    m_pipe = pipe;
    const auto deadline = std::chrono::steady_clock::now() +
                          std::chrono::milliseconds(5000 - m_elapsed.elapsed());
    auto* watcher = new QFutureWatcher<Snapshot>(this);
    connect(watcher, &QFutureWatcher<Snapshot>::finished, this, [this, watcher, pipe] {
        watcher->deleteLater();
        if (m_pipe != pipe) return;
        if (!m_offer || QGuiApplication::clipboard()->mimeData() != m_offer.data())
            return reject(QStringLiteral("changed"));
        const auto result = watcher->result();
        m_pipe.reset();
        m_offer.clear();
        m_state = result.state;
        m_data = result.bytes;
        emit stateChanged();
    });
    watcher->setFuture(QtConcurrent::run([pipe, deadline, image] {
        return readDocument(pipe, deadline, image);
    }));
#endif
}
}
