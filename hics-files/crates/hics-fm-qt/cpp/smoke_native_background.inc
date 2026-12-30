// Controlled Weston fixture: observe actual root; never synthesize Qt input here.
// Include inside SmokeProbe::check after root/model/window validation.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_BACKGROUND") == 1) {
    static bool initialized = false;
    static QElapsedTimer lifetime;
    const QString statePath = qEnvironmentVariable("HICS_FM_NATIVE_INPUT_STATE");
    if (!statePath.startsWith(QStringLiteral("/var/tmp/dpfm/"))) { finishSmoke(850); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    const QString viewMode = qEnvironmentVariable("HICS_FM_NATIVE_VIEW_MODE", "list");
    if (viewMode != QStringLiteral("list") && viewMode != QStringLiteral("icons")) { finishSmoke(859); return; }
    if (view && view->property("mode").toString() != viewMode) {
        view->setProperty("mode", viewMode);
        QTimer::singleShot(10, this, &SmokeProbe::check);
        return;
    }
    auto* viewport = root->findChild<QQuickItem*>(viewMode == QStringLiteral("icons") ? "gridViewport" : "listViewport");
    auto* projection = qobject_cast<QAbstractItemModel*>(model);
    if (!initialized) { lifetime.start(); initialized = true; }
    if (lifetime.elapsed() > 15000) { finishSmoke(851); return; }
    if (QFile::exists(statePath + QStringLiteral(".finish"))) {
        static bool capturing = false;
        if (capturing) return;
        if (m_copyJobGrab) { QTimer::singleShot(10, this, &SmokeProbe::check); return; }
        capturing = true;
        const QString framePath = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT");
        if (!framePath.startsWith(QStringLiteral("/var/tmp/dpfm/"))) { finishSmoke(855); return; }
        // The probe owns this asynchronous grab; receiver lifetime disconnects ready,
        // and the member releases the image on probe destruction or completion.
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { finishSmoke(856); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, framePath] {
            const bool saved = m_copyJobGrab->saveToFile(framePath);
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(857); return; }
            std::fprintf(stderr, "PASS: controlled native background input fixture completed; external driver owns assertions\n");
            finishSmoke(0);
        });
        QTimer::singleShot(2000, this, [this] {
            if (m_copyJobGrab) { m_copyJobGrab.clear(); finishSmoke(858); }
        });
        return;
    }
    const bool scrolling = qEnvironmentVariableIntValue("HICS_FM_NATIVE_SCROLL") == 1;
    // A real move removes exactly the requested entries from the source.
    // Keep reporting until the model and the transfer queue have both settled.
    const int moved = qEnvironmentVariableIntValue("HICS_FM_NATIVE_MOVE_ROWS");
    const int rows = projection ? projection->rowCount() : -1;
    const bool afterMove = !scrolling && (moved == 1 || moved == 2)
        && root->property("dropSerial").toInt() > 0 && rows == 3 - moved;
    if (view && viewport && (rows == (scrolling ? 203 : 3) || afterMove)
        && !model->property("busy").toBool() && window->isExposed()) {
        static bool connected = false;
        if (!connected) {
            connected = true;
            // Literal ABI baseline, independent of the current C++ enum order.
            const QList<QByteArray> baseline{
                "name", "isDirectory", "entryId", "entryUri", "isSelected", "size",
                "modified", "allocated", "kindId", "nameHex", "mime", "iconSymbol",
                "linkBadge", "sizeBytes", "allocatedBytes", "typeDescription",
                "modifiedAvailable", "modifiedNsec", "modifiedText"
            };
            const auto roles = projection->roleNames();
            for (int i = 0; i < baseline.size(); ++i) {
                const int role = Qt::UserRole + 1 + i;
                if (roles.value(role) != baseline.at(i) || roles.values().count(baseline.at(i)) != 1) {
                    qWarning() << "folder role changed" << role << baseline.at(i) << roles.value(role);
                    finishSmoke(859);
                    return;
                }
            }
            std::fprintf(stderr, "PASS: folder role ABI 257..275\n");
            view->setProperty("singleClickOpen", qEnvironmentVariableIntValue("HICS_FM_NATIVE_SINGLE_CLICK") == 1);
        }
        QQuickItem* rowItem = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, rowItem), Q_ARG(int, 0));
        if (scrolling && !rowItem) rowItem = viewport;
        if (rowItem) {
            const auto rowPoint = rowItem->mapToScene(QPointF(std::min(150.0, rowItem->width() / 2), rowItem->height() / 2));
            const auto background = viewport->mapToScene(QPointF(viewport->width() / 2, viewport->height() - 2));
            bool hitsRow = false;
            for (int index = 0; !scrolling && index < projection->rowCount(); ++index) {
                QQuickItem* candidate = nullptr;
                QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, candidate), Q_ARG(int, index));
                if (candidate && candidate->mapRectToScene(candidate->boundingRect()).contains(background)) hitsRow = true;
            }
            if (hitsRow) { finishSmoke(853); return; }
            QQuickItem* fileRow = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, fileRow), Q_ARG(int, 1));
            const auto source = fileRow ? fileRow->mapToScene(fileRow->boundingRect().center()) : QPointF();
            auto* receiver = view->findChild<QQuickItem*>("fileDropTarget");
            static bool capturedTarget = false;
            if (receiver && !capturedTarget && receiver->property("containsDrag").toBool()
                && (!receiver->property("destination").toString().isEmpty()
                    || !receiver->property("reason").toString().isEmpty())) {
                const auto frame = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".drag.png";
                if (!frame.startsWith(QStringLiteral("/var/tmp/dpfm/"))) { finishSmoke(855); return; }
                capturedTarget = true;
                m_copyJobGrab = window->contentItem()->grabToImage();
                if (!m_copyJobGrab) { finishSmoke(856); return; }
                connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, frame] {
                    const bool saved = m_copyJobGrab->saveToFile(frame);
                    m_copyJobGrab.clear();
                    if (!saved) finishSmoke(857);
                });
            }
            auto* pasteJob = root->findChild<QObject*>("pasteJob");
            const bool pastePrepared = pasteJob && pasteJob->property("prepared").toBool();
            const QJsonObject state{
                {"scrollY", viewport->property("contentY").toDouble()},
                {"scrollLimit", view->property("scrollLimit").toInt()},
                {"edgeSpeed", view->property("edgeSpeed").toDouble()},
                {"bandActive", view->property("bandActive").toBool()},
                {"gapY", rowItem->mapToScene(QPointF(0, rowItem->height()+1)).y()},
                {"sourceX",source.x()}, {"sourceY",source.y()},
                {"visibleRows",rows},
                {"dropSerial",root->property("dropSerial").toInt()},
                {"dropReturning",receiver && receiver->property("returning").toBool()},
                {"dropPending",receiver && (receiver->property("pending").toBool()
                    || !receiver->property("releasedUri").toString().isEmpty())},
                {"dropMode",receiver ? receiver->property("mode").toString() : QString()},
                {"dropUri",receiver ? receiver->property("destination").toString() : QString()},
                {"dropReason",receiver ? receiver->property("reason").toString() : QString()},
                {"lastDropRaw",receiver ? receiver->property("lastRaw").toString() : QString()},
                {"lastDropSources",receiver ? receiver->property("lastSources").toString() : QString()},
                {"lastDropReason",receiver ? receiver->property("lastReason").toString() : QString()},
                {"dropMime",model->property("dropMime").toString()},
                {"lastDeferredRaw",receiver ? receiver->property("lastDeferredRaw").toString() : QString()},
                {"lastDeferredRequested",receiver ? receiver->property("lastDeferredRequested").toBool() : false},
                {"pid", static_cast<qint64>(QCoreApplication::applicationPid())},
                {"rowX", rowPoint.x()}, {"rowY", rowPoint.y()},
                {"backgroundX", background.x()}, {"backgroundY", background.y()},
                {"selectedCount", model->property("selectedCount").toInt()},
                {"pendingOpenRow", view->property("pendingOpenRow").toInt()},
                {"singleClickOpen", view->property("singleClickOpen").toBool()},
                {"viewMode", view->property("mode").toString()},
                {"canPasteFiles", root->property("canPasteFiles").toBool()},
                {"anyModalOpen", root->property("anyModalOpen").toBool()},
                {"pasteJobsIdle", root->property("pasteJobsIdle").toBool()},
                {"pastePrepared", pastePrepared},
                {"lastDropGate", QJsonObject::fromVariantMap(root->property("lastDropGate").toMap())},
                {"pendingTransfer", root->property("pendingTransfer").isValid() && !root->property("pendingTransfer").isNull()},
                {"pasteError", root->property("pasteReport").toMap().value("error").toString()},
                {"location", model->property("location").toString()},
                {"doubleClickInterval", QGuiApplication::styleHints()->mouseDoubleClickInterval()},
                {"elapsed", lifetime.elapsed()}
            };
            QSaveFile output(statePath);
            if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(state).toJson()) < 0 || !output.commit()) { finishSmoke(854); return; }
        }
    }
    QTimer::singleShot(10, this, &SmokeProbe::check);
    return;
}
