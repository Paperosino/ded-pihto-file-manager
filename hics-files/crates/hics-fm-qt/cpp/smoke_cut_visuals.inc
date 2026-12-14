// Included inside SmokeProbe::check; private fixtures, actual product input routes.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CUT_VISUALS") == 1) {
    struct CutVisualSmoke { int stage = 0; int mode = 0; bool probesStarted = false; bool probesDone = false; QPointer<hics::WaylandClipboardReader> reader; int readyCount = 0; QString selection; qint64 selectionDeadline = 0; QPointF stablePoint; bool pointSeen = false; QElapsedTimer elapsed; QSharedPointer<QQuickItemGrabResult> grab; };
    static CutVisualSmoke cut;
    if (!cut.elapsed.isValid()) cut.elapsed.start();
    const auto fail = [&](const char* why) { qWarning() << "FAIL actual GUI Cut visuals" << cut.mode << cut.stage << why; QCoreApplication::exit(890); };
    const auto tick = [&] { QTimer::singleShot(30, this, &SmokeProbe::check); };
    if (cut.elapsed.elapsed() > 20000) { fail("bounded readiness"); return; }
    if (!window->property("cutVisualObserver").toBool()) {
        window->setProperty("cutVisualObserver", true);
        auto* observer = new NativeClipboardEnterObserver(window);
        observer->entered = [window] { window->setProperty("cutVisualNativeEntered", true); };
        window->installEventFilter(observer);
        window->hide();
        QMetaObject::invokeMethod(window, [window] { window->show(); window->requestActivate(); }, Qt::QueuedConnection);
        tick(); return;
    }
    if (!window->isActive() || !window->property("cutVisualNativeEntered").toBool()) { tick(); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    if (!view) { fail("folder view"); return; }
    const auto source = qEnvironmentVariable("HICS_FM_TEST_CUT_SOURCE");
    const auto name = qEnvironmentVariable("HICS_FM_TEST_CUT_NAME");
    const QStringList modes {"list", "icons", "tree", "columns", "gallery"};
    const int shortcuts[] {Qt::Key_2, Qt::Key_1, Qt::Key_4, Qt::Key_3, Qt::Key_5};
    std::function<QQuickItem*(QQuickItem*, const QString&, const QString&)> find;
    find = [&](QQuickItem* parent, const QString& objectName, const QString& text) -> QQuickItem* {
        if (!parent || !parent->isVisible()) return nullptr;
        auto displayed = parent->property("text").toString();
        if (displayed.startsWith(QChar(0x2068))) displayed.remove(0, 1);
        if (displayed.endsWith(QChar(0x2069))) displayed.chop(1);
        if (parent->objectName() == objectName && (text.isEmpty() || displayed == text)) return parent;
        for (auto* child : parent->childItems()) if (auto* item = find(child, objectName, text)) return item;
        return nullptr;
    };
    const auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers); QCoreApplication::sendEvent(window, &press);
        QKeyEvent release(QEvent::KeyRelease, code, modifiers); QCoreApplication::sendEvent(window, &release);
    };
    const auto click = [&](QQuickItem* item, Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled() || item->width() <= 0 || item->height() <= 0) return false;
        const auto point = item->mapRectToScene(item->boundingRect()).center();
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier); move.setTimestamp(cut.elapsed.elapsed() + 1); QCoreApplication::sendEvent(window, &move);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, Qt::NoModifier); press.setTimestamp(cut.elapsed.elapsed() + 2); QCoreApplication::sendEvent(window, &press);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, Qt::NoModifier); release.setTimestamp(cut.elapsed.elapsed() + 3); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    const auto selection = [&]() {
        if (view->property("treeActive").toBool()) {
            QVariant result;
            QMetaObject::invokeMethod(view, "treeSelectedSourcesJson", Q_RETURN_ARG(QVariant, result));
            return result.toString();
        }
        auto* active = view->property("activeDirectoryModel").value<QObject*>();
        QString result;
        if (active) QMetaObject::invokeMethod(active, "selectedSourcesJson", Q_RETURN_ARG(QString, result));
        return result;
    };
    auto& tracker = hics::ClipboardIntentTracker::instance();
    if (cut.stage == 0) { cut.pointSeen = false; view->forceActiveFocus(); key(shortcuts[cut.mode], Qt::ControlModifier); cut.stage = 1; tick(); return; }
    auto* label = find(view, "cutVisualName", name);
    if (cut.stage == 1) {
        if (view->property("mode").toString() != modes[cut.mode] || !label) { tick(); return; }
        const auto point = label->mapRectToScene(label->boundingRect()).center();
        if (!cut.pointSeen || point != cut.stablePoint) { cut.pointSeen = true; cut.stablePoint = point; tick(); return; }
        if (cut.mode == 0) {
            if (tracker.active() || tracker.isCut(source) || qAbs(label->opacity() - 1) > 0.001
                || find(view, "cutVisualBadge", "Cut")) { fail("unexpected restored Cut"); return; }
            if (qEnvironmentVariable("HICS_TEST_CUT_PHASE") == QStringLiteral("verify"))
                std::fprintf(stderr, "PASS clean Cut state after restart\n");
        }
        qInfo() << "Cut visual pointer" << cut.mode << point << "label" << label->size() << "selection before" << view->property("selectionCount");
        if (!click(label)) { fail("visible file pointer selection"); return; }
        cut.selectionDeadline = cut.elapsed.elapsed() + 1000;
        cut.stage = 2; tick(); return;
    }
    if (cut.stage == 2) {
        if (view->property("selectionCount").toInt() != 1) { if (cut.elapsed.elapsed() < cut.selectionDeadline) { tick(); return; } qWarning() << "Cut visual selection after" << view->property("selectionCount") << "model selected" << model->property("selectedCount"); fail("pointer selection count"); return; }
        cut.selection = selection();
        if (cut.selection.isEmpty() || !cut.selection.contains(source)) { fail("exact selected URI before Cut"); return; }
        if (cut.mode == 0) { if (!click(label, Qt::RightButton)) { fail("context pointer"); return; } cut.stage = 3; }
        else { key(Qt::Key_X, Qt::ControlModifier); cut.stage = 4; }
        tick(); return;
    }
    if (cut.stage == 3) {
        if (!click(find(window->contentItem(), "cutFilesAction", {}))) { tick(); return; }
        cut.stage = 4; tick(); return;
    }
    if (cut.stage == 4) {
        for (const auto* menuName : {"fileContextMenu", "treeContextMenu", "backgroundContextMenu"}) {
            const auto* menu = root->findChild<QObject*>(menuName);
            if (menu && menu->property("visible").toBool()) { tick(); return; }
        }
        const auto receipt = tracker.latest();
        if (!tracker.active() || !tracker.isCut(source) || !tracker.ownsPublished(receipt) || !label) { tick(); return; }
        if (qAbs(label->opacity() - 0.55) > 0.001 || !find(view, "cutVisualBadge", "Cut")) { fail("visible name opacity/badge"); return; }
        if (modes[cut.mode] == "tree") {
            auto* badge = find(view, "cutVisualBadge", "Cut");
            if (badge->mapToItem(view, QPointF(badge->width(), 0)).x() >= view->width() - 2) {
                fail("tree badge overlaps focus outline"); return;
            }
        }
        if (receipt->payload[0] != source.toUtf8() + "\r\n" || receipt->payload[1] != "cut\n" + source.toUtf8() || receipt->payload[2] != "1") { fail("exact cut URI payload"); return; }
        if (cut.mode == 0 && !cut.probesDone) {
            if (!cut.probesStarted) {
                cut.probesStarted = true;
                QPointer<hics::WaylandClipboardReader> deleted = new hics::WaylandClipboardReader(window);
                connect(deleted, &hics::WaylandClipboardReader::readReceiptChanged, window, [deleted] { delete deleted.data(); });
                deleted->read();
                if (deleted) { fail("reader deletion during receipt signal"); return; }
                cut.reader = new hics::WaylandClipboardReader(window);
                connect(cut.reader, &hics::WaylandClipboardReader::readReceiptChanged, window, [] {
                    if (!cut.reader || cut.reader->lastReadReceipt().isEmpty() || cut.reader->property("nestedStarted").toBool()) return;
                    cut.reader->setProperty("nestedStarted", true);
                    if (!cut.reader->read()) QCoreApplication::exit(892);
                });
                connect(cut.reader, &hics::WaylandClipboardReader::failed, window, [](const QString& error) { qWarning() << "FAIL Cut reader probe" << error; QCoreApplication::exit(893); });
                connect(cut.reader, &hics::WaylandClipboardReader::ready, window, [source](const QStringList& uris, bool isCut) {
                    if (++cut.readyCount != 1 || !isCut || uris != QStringList{source} || !cut.reader->property("nestedStarted").toBool()) { QCoreApplication::exit(894); return; }
                    cut.probesDone = true;
                });
                if (!cut.reader->read()) { fail("native reader probe start"); return; }
            }
            tick(); return;
        }
        if (cut.reader) { delete cut.reader.data(); cut.reader = nullptr; }
        if (qEnvironmentVariable("HICS_TEST_CUT_PHASE") == QStringLiteral("seed")) {
            std::fprintf(stderr, "PASS exit with active Cut\n");
            QCoreApplication::exit(0);
            return;
        }
        cut.grab = window->contentItem()->grabToImage();
        if (!cut.grab) { fail("cut capture"); return; }
        cut.stage = 5;
        connect(cut.grab.data(), &QQuickItemGrabResult::ready, this, [this, window] {
            const auto path = qEnvironmentVariable("HICS_FM_TEST_CUT_FRAMES") + QStringLiteral("/cut-%1.png").arg(cut.mode);
            if (!cut.grab->image().save(path)) { QCoreApplication::exit(891); return; }
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &release);
            cut.selectionDeadline = cut.elapsed.elapsed()+500; cut.stage = 6; QTimer::singleShot(30, this, &SmokeProbe::check);
        });
        return;
    }
    if (cut.stage == 5) return;
    if (cut.stage == 6) {
        const auto receipt = tracker.latest();
        if (tracker.active() || !tracker.ownsPublished(receipt)) { tick(); return; }
        // The tracker coalesces changed() on the event loop. Check observable
        // bindings after publication, including the gallery's two delegates.
        if (!label || qAbs(label->opacity() - 1) > 0.001 || find(view, "cutVisualBadge", "Cut")) {
            if (cut.elapsed.elapsed() > cut.selectionDeadline) { fail("Escape restores visuals"); return; }
            tick(); return;
        }
        if (view->property("selectionCount").toInt() != 1 || selection() != cut.selection || receipt->payload[0] != source.toUtf8() + "\r\n" || receipt->payload[1] != "copy\n" + source.toUtf8() || receipt->payload[2] != "0") { fail("Escape selection/exact copy downgrade"); return; }
        std::fprintf(stderr, "PASS actual GUI Cut visuals mode %d name opacity badge Escape selection exact URI downgrade\n", cut.mode);
        if (++cut.mode == 5) { QCoreApplication::exit(0); return; }
        cut.stage = 0; tick(); return;
    }
    return;
}
