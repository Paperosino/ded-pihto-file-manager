#include "clipboard_barrier.h"
#include <QThread>
#include <wayland-client.h>
#include <cerrno>
namespace hics {
ClipboardBarrier::ClipboardBarrier(QObject* parent) : QObject(parent) {
    m_timeout.setSingleShot(true);
    connect(&m_timeout,&QTimer::timeout,this,[this] { resolve(false); });
}
ClipboardBarrier::~ClipboardBarrier() { if (m_callback) wl_callback_destroy(m_callback); }
bool ClipboardBarrier::start(wl_display* display, int timeoutMs) {
    Q_ASSERT(QThread::currentThread() == thread());
    if (busy() || !display || timeoutMs < 1 || timeoutMs > 5000) return false;
    m_token = std::make_shared<std::atomic_bool>(false);
    m_callback = wl_display_sync(display);
    if (!m_callback) { m_token.reset();return false; }
    static const wl_callback_listener listener = {
        [](void* data, wl_callback*, uint32_t) { static_cast<ClipboardBarrier*>(data)->resolve(true); }
    };
    wl_callback_add_listener(m_callback,&listener,this);
    m_timeout.start(timeoutMs);
    if (wl_display_flush(display) < 0 && errno != EAGAIN) resolve(false);
    return true;
}
void ClipboardBarrier::cancel() { if (busy()) resolve(false); }
void ClipboardBarrier::resolve(bool success) {
    if (!m_token) return;
    if (!success) m_token->store(true);
    if (m_callback) { wl_callback_destroy(m_callback);m_callback = nullptr; }
    m_timeout.stop();
    if (m_queued) return;
    m_queued = true;
    const auto token = m_token;
    QMetaObject::invokeMethod(this,[this,token] {
        if (m_token != token) return;
        m_token.reset();m_queued = false;
        emit finished(!token->load());
    },Qt::QueuedConnection);
}
}
