#pragma once
#include <QObject>
#include <QTimer>
#include <atomic>
#include <memory>
struct wl_display;
struct wl_callback;
namespace hics {
// Asynchronous wl_display.sync. Cancellation also invalidates a queued done callback.
class ClipboardBarrier final : public QObject {
    Q_OBJECT
public:
    explicit ClipboardBarrier(QObject* parent = nullptr);
    ~ClipboardBarrier() override;
    bool start(wl_display* display, int timeoutMs = 5000);
    bool busy() const { return bool(m_token); }
    void cancel();
signals:
    void finished(bool success);
private:
    void resolve(bool success);
    wl_callback* m_callback = nullptr;
    QTimer m_timeout;
    std::shared_ptr<std::atomic_bool> m_token;
    bool m_queued = false;
};
}
