// Only the Rust unit-test binary injects faults. Both requests are invalid
// selections, so this diagnostic never needs to open a file.
static int checkPanicBoundary(QQmlApplicationEngine& engine, const QString& source) {
    CopyJob job;
    QQmlContext context(engine.rootContext());
    context.setContextProperty("observedJob", &job);
    QQmlComponent component(&engine);
    component.setData(R"(
        import QtQuick
        Item {
            id: indicator
            visible: observedJob.busy
            property int busyEdges: 0
            property bool stale: false
            Connections {
                target: observedJob
                function onBusyChanged() { indicator.busyEdges += 1 }
                function onSnapshotChanged() {
                    if (observedJob.snapshot === "stale") indicator.stale = true
                }
            }
        }
    )", QUrl());
    // QQuickItem::visible reflects effective visibility. A detached root
    // cannot become visible again after its initial busy=false binding.
    QQuickWindow window;
    window.resize(160, 48);
    QScopedPointer<QObject> indicator(component.create(&context));
    if (!indicator) {
        qWarning() << component.errors();
        return 1;
    }
    auto* item = qobject_cast<QQuickItem*>(indicator.data());
    if (!item) return 7;
    item->setParentItem(window.contentItem());
    item->setSize(window.size());
    window.show();
    if (item->isVisible()) return 8;
    QEventLoop loop;
    QTimer deadline;
    deadline.setSingleShot(true);
    QObject::connect(&deadline, &QTimer::timeout, &loop, &QEventLoop::quit);
    QObject::connect(&job, &CopyJob::busyChanged, &loop, [&] {
        if (!job.property("busy").toBool()) loop.quit();
    });
    for (int attempt = 0; attempt < 2; ++attempt) {
        job.start(attempt ? QStringLiteral("arc024-retry") : source, QString(), false, false);
        if (!indicator->property("visible").toBool()) return 2;
        deadline.start(5000);
        loop.exec();
        if (!deadline.isActive()) return 3;
        deadline.stop();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        const auto report = QJsonDocument::fromJson(job.property("snapshot").toString().toUtf8()).object();
        if (job.property("busy").toBool() || indicator->property("visible").toBool()
            || indicator->property("busyEdges").toInt() != 2 * (attempt + 1)
            || indicator->property("stale").toBool() || report.value("phase").toInt() != 5
            || report.value("error").toString().isEmpty()
            || job.property("hasReport").toBool() != (attempt == 1)) return 4 + attempt;
    }
    return 0;
}
