// Namespace-level include. Exercises eager own state, not compositor acceptance.
namespace {
bool clipboard_cut_contract() {
    auto& tracker = hics::ClipboardIntentTracker::instance();
    const QByteArray raw("file:///tmp/cut%20name%25%FF");
    const QString uri = QString::fromLatin1(raw);
    auto cut = [&] {
        const auto ticket = tracker.begin();
        tracker.setCutUris(ticket, {uri});
        const auto receipt = tracker.pending();
        auto* data = new QMimeData;
        data->setData("text/uri-list", raw + "\r\n");
        data->setData("x-special/gnome-copied-files", "cut\n" + raw);
        data->setData("application/x-kde-cutselection", "1");
        data->setData("text/plain", raw);
        tracker.publish(ticket, data);
        return receipt;
    };
    auto receipt = cut();
    if (!tracker.active() || !tracker.isCut(uri) || tracker.isCut(uri + "x")) return false;
    if (!tracker.cancelCut() || tracker.active() || tracker.consumeCut(receipt)) return false;
    const auto copy = tracker.latest();
    if (!tracker.ownsPublished(copy) || copy->payload[0] != raw + "\r\n"
        || copy->payload[1] != "copy\n" + raw || copy->payload[2] != "0"
        || copy->payload[3] != raw || tracker.cancelCut()) return false;

    receipt = cut();
    const auto oldReceipt = receipt;
    receipt = cut(); // New cut with identical bytes still has a distinct receipt.
    if (tracker.consumeCut(oldReceipt) || !tracker.active() || !tracker.ownsPublished(receipt)) return false;
    if (!tracker.consumeCut(receipt) || tracker.active() || tracker.consumeCut(receipt)) return false;

    receipt = cut();
    auto* foreign = new QMimeData;
    foreign->setText("foreign contents");
    QGuiApplication::clipboard()->setMimeData(foreign);
    if (tracker.active() || tracker.isCut(uri) || tracker.cancelCut() || tracker.consumeCut(receipt)
        || QGuiApplication::clipboard()->mimeData() != foreign) return false;

    receipt = cut();
    tracker.fail(receipt->ticket); // Deliberate intent invalidation rejects even a retained receipt.
    if (tracker.active() || tracker.consumeCut(receipt)) return false;
    // A view/model can disappear after publication while the app-owned cut survives.
    auto* projection = new hics::FolderModelShim;
    QEventLoop loop;
    QTimer watchdog;
    watchdog.setSingleShot(true);
    bool timeout = false;
    QObject::connect(projection, &hics::FolderModelShim::clipboardChanged, &loop, [&] {
        if (!projection->clipboardBusy()) loop.quit();
    });
    QObject::connect(&watchdog, &QTimer::timeout, &loop, [&] { timeout = true;loop.quit(); });
    projection->copyUris({uri}, 3);
    watchdog.start(2000);
    if (projection->clipboardBusy()) loop.exec();
    const bool published = !timeout && projection->clipboardError().isEmpty() && tracker.active();
    const auto projectedReceipt = tracker.latest();
    delete projection;
    if (!published || !tracker.active() || !tracker.ownsPublished(projectedReceipt)) return false;
    // A failed/partial paste performs no consume; the same exact intent remains cut.
    receipt = cut();
    if (!tracker.active() || !tracker.ownsPublished(receipt)) return false;
    return tracker.cancelCut() && !tracker.active();
}
}
