// Namespace-level include. Own eager snapshot/worker contract, NOT native acceptance.
#include <QEventLoop>
#include <QTimer>
#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
namespace {
bool clipboard_snapshot_contract() {
    auto& tracker = hics::ClipboardIntentTracker::instance();
    const auto raw = QByteArray("file:///tmp/hics-native%20snapshot%25%FF.txt");
    const std::array<QByteArray, 4> bytes{raw + "\r\n", "cut\n" + raw + "\n", "1", raw};
    auto ticket = tracker.begin();
    auto receipt = tracker.pending();
    auto* mime = new QMimeData;
    const std::array<QString, 4> formats{QStringLiteral("text/uri-list"), QStringLiteral("x-special/gnome-copied-files"),
        QStringLiteral("application/x-kde-cutselection"), QStringLiteral("text/plain")};
    for (size_t i = 0; i < bytes.size(); ++i) mime->setData(formats[i], bytes[i]);
    tracker.publish(ticket, mime);
    if (!receipt || !receipt->snapshot || receipt->present != 15 || receipt->payload != bytes
        || !tracker.ownsPublished(receipt)) return false;

    // Both successful delivery and immediate cancellation use the actual worker.
    // cancel runs before dispatching any queued completion, with no timing sleep.
    for (bool cancel : {false, true}) {
        hics::ClipboardPipeReader reader;
        QEventLoop loop;
        QTimer watchdog;
        watchdog.setSingleShot(true);
        int ready = 0, failed = 0, transitions = 0;
        bool payload = false, terminalIdle = false, timedOut = false;
        QObject::connect(&reader, &hics::ClipboardPipeReader::busyChanged, &loop, [&] { ++transitions; });
        QObject::connect(&reader, &hics::ClipboardPipeReader::ready, &loop, [&](const QStringList& uris, bool cut) {
            ++ready; payload = uris == QStringList{QString::fromLatin1(raw)} && cut;
            terminalIdle = !reader.busy(); loop.quit();
        });
        QObject::connect(&reader, &hics::ClipboardPipeReader::failed, &loop, [&](const QString& error) {
            ++failed; payload = !error.isEmpty(); terminalIdle = !reader.busy(); loop.quit();
        });
        QObject::connect(&watchdog, &QTimer::timeout, &loop, [&] { timedOut = true; loop.quit(); });
        if (!reader.startSnapshot(receipt) || !reader.busy() || reader.startSnapshot(receipt)) return false;
        if (cancel) { reader.cancel(); if (!reader.busy()) return false; }
        watchdog.start(2000);
        loop.exec();
        if (timedOut || !payload || !terminalIdle || transitions != 2
            || ready != (cancel ? 0 : 1) || failed != (cancel ? 1 : 0)) return false;
    }
    // Refusal must never start work or advertise busy.
    hics::ClipboardPipeReader refusing;
    auto absent = std::make_shared<hics::ClipboardIntent>();
    if (refusing.startSnapshot({}) || refusing.startSnapshot(absent) || refusing.busy()) return false;

    // Test the aggregate publication limit, including all four MIME representations.
    constexpr qsizetype limit = 4 * 1024 * 1024;
    for (bool excessive : {false, true}) {
        ticket = tracker.begin();
        const auto bounded = tracker.pending();
        auto* data = new QMimeData;
        data->setData(QStringLiteral("text/plain"), QByteArray(limit - 1, 'x'));
        data->setData(QStringLiteral("application/x-kde-cutselection"), excessive ? QByteArray("11") : QByteArray("1"));
        tracker.publish(ticket, data);
        if (!bounded || bounded->snapshot == excessive || bounded->present != 12) return false;
        if (excessive) {
            for (const auto& part : bounded->payload) if (!part.isEmpty()) return false;
            if (refusing.startSnapshot(bounded) || refusing.busy()) return false;
        } else if (bounded->payload[2].size() + bounded->payload[3].size() != limit) return false;
    }
    // No claim about WaylandClipboardReader owner-loss: its display/focus path must
    // be exercised in the native suite, not replaced with an offscreen worker.
    return true;
}
}
