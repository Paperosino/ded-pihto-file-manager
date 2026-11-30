#pragma once
#include "clipboard_barrier.h"
#include <QFutureWatcher>
#include "filename_clipboard_stream.h"
#include <QClipboard>
#include <QElapsedTimer>
#include <QMimeData>
#include <QObject>
#include <QPointer>
#include <QString>
#include <QTimer>
#include <functional>

struct wl_seat;
namespace hics {
class FilenameClipboardReader final : public QObject {
public:
    // Callback and every Qt access stay on this object's thread.
    using Completion = std::function<void(QString, bool, QString)>;
    explicit FilenameClipboardReader(QObject* parent = nullptr);
    ~FilenameClipboardReader() override;
    void read(bool primary, Completion completion);
    void cancel();
    static void publishText(const QString& text, bool primary = false);
private:
    void begin();
    void receiveOffer();
    void finish(QString text, bool truncated, QString error);
    ClipboardBarrier m_barrier;
    QFutureWatcher<FilenameClipboardStream::Result> m_worker;
    std::shared_ptr<FilenameClipboardStream> m_stream;
    std::shared_ptr<std::atomic_bool> m_request;
    std::shared_ptr<std::atomic_bool> m_workerRequest;
    std::shared_ptr<std::atomic_bool> m_barrierRequest;
    Completion m_completion;
    QClipboard::Mode m_mode = QClipboard::Clipboard;
    QPointer<const QMimeData> m_source;
    QElapsedTimer m_elapsed;
    QTimer m_timeout;
    wl_display* m_display = nullptr;
    wl_seat* m_seat = nullptr; // Qt-owned identity, never dereferenced.
    bool m_workerActive = false;
    bool m_captured = false;
};
}
