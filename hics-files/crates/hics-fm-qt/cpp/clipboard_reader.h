#pragma once
#include <QObject>
#include <QPointer>
#include <QFutureWatcher>
#include <QStringList>
#include <QTimer>
#include <QHash>
#include <QElapsedTimer>
#include <array>
#include <atomic>
#include <memory>
class QMimeData;
struct wl_display;
struct wl_callback;

namespace hics {
struct ClipboardIntent;
struct ClipboardReadResult { QStringList uris; bool cut = false; QString error; };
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
// Owns at most four pipe read ends. Workers never access Qt objects or foreign QMimeData.
class ClipboardPipeReader final : public QObject {
    Q_OBJECT
public:
    explicit ClipboardPipeReader(QObject* parent = nullptr);
    ~ClipboardPipeReader() override;
    bool busy() const { return m_busy; }
    // Always consumes all supplied FDs, including on refusal. Order: URI, GNOME, KDE, text.
    std::shared_ptr<const std::atomic_bool> start(std::array<int, 4> descriptors, int timeoutMs = 5000);
    bool isCurrent(const std::shared_ptr<const std::atomic_bool>& token) const {
        return m_busy && token && token == m_cancel && !token->load();
    }
    bool startSnapshot(const std::shared_ptr<const ClipboardIntent>& intent);
    void cancel();
signals:
    void busyChanged();
    void ready(const QStringList& uris, bool cut);
    void failed(const QString& error);
private:
    QFutureWatcher<ClipboardReadResult> m_worker;
    std::shared_ptr<std::atomic_bool> m_cancel;
    bool m_busy = false;
};

// Async FD receive through Qt's exact selected offer. No competing data device.
class WaylandClipboardReader final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString lastReadReceipt READ lastReadReceipt NOTIFY readReceiptChanged)
public:
    explicit WaylandClipboardReader(QObject* parent = nullptr);
    ~WaylandClipboardReader() override;
    bool busy() const { return bool(m_request); }
    QString lastReadReceipt() const { return m_lastReadReceipt; }
    Q_INVOKABLE bool consumeCutReceipt(const QString& receipt);
    Q_INVOKABLE bool read();
    Q_INVOKABLE void cancel();
signals:
    void busyChanged();
    void readReceiptChanged();
    void ready(const QStringList& uris, bool cut);
    void failed(const QString& error);
private:
    QString m_lastReadReceipt;
    QHash<QString, std::shared_ptr<const ClipboardIntent>> m_receipts;
    struct State;
    std::unique_ptr<State> m_state;
    ClipboardPipeReader m_reader;
    ClipboardBarrier m_barrier;
    QElapsedTimer m_elapsed;
    std::shared_ptr<std::atomic_bool> m_request;
    // Retain latest request identity through completion to reject nested deliveries.
    std::shared_ptr<std::atomic_bool> m_readEpoch;
    std::shared_ptr<const ClipboardIntent> m_copyIntent;
    std::shared_ptr<const ClipboardIntent> m_copyBaseline;
    QTimer m_copyTimeout;
    bool m_waitingCopy = false;
    bool m_ownSnapshotRead = false;
    bool m_copyBaselineLive = false;
    bool m_foreignRead = false;
    QPointer<const QMimeData> m_foreignMime;
    void checkCopy();
    void startBarrier();
    void receiveOffer(int timeoutMs);
    void finish(const QStringList& uris, bool cut, const QString& error);
    void clipboardChanged();
};
}
