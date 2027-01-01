// Included inside SmokeProbe::check. Only private driver-created fixtures are used.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PASTE") == 1) {
    struct PasteSmoke { int decision = 0; int renderedDecision = -1; bool awaitingLayout = false; QRectF actionRect; bool clearSynced = false; bool retainedOfferRead = false; QPointer<hics::WaylandClipboardReader> retainedReader; QPointer<hics::ClipboardBarrier> clearBarrier; int stage = 0; QElapsedTimer elapsed; QSharedPointer<QQuickItemGrabResult> grab; };
    static PasteSmoke paste;
    if (!paste.elapsed.isValid()) paste.elapsed.start();
    if (qEnvironmentVariableIsSet("HICS_FM_TEST_AS") && !qEnvironmentVariable("HICS_FM_TEST_AS").isEmpty() && paste.elapsed.elapsed()>8000) {
        window->grabWindow().save(m_output+".timeout.png");
        qWarning() << "Paste As timeout stage" << paste.stage; finishSmoke(880); return;
    }
    const auto fail = [&](const char* why) { qWarning() << "FAIL actual GUI Paste stage" << paste.stage << why; finishSmoke(880); };
    const auto tick = [&] { QTimer::singleShot(30, this, &SmokeProbe::check); };
    if (paste.elapsed.elapsed() > 20000) { fail("bounded clipboard/operation readiness"); return; }
    if (!window->property("pasteInputObserver").toBool()) {
        window->setProperty("pasteInputObserver", true);
        auto* observer = new NativeClipboardEnterObserver(window);
        observer->entered = [window] { window->setProperty("pasteNativeEntered", true); };
        window->installEventFilter(observer);
        // Force a genuine compositor leave/enter after installing the observer.
        window->hide();
        QMetaObject::invokeMethod(window, [window] { window->show(); window->requestActivate(); }, Qt::QueuedConnection);
        tick(); return;
    }
    if (!window->isActive() || !window->property("pasteNativeEntered").toBool()) { tick(); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* viewport = root->findChild<QQuickItem*>("listViewport");
    auto* projection = qobject_cast<QAbstractItemModel*>(model);
    if (!view || !viewport || !projection) { fail("missing product list"); return; }
    std::function<QQuickItem*(QQuickItem*, const QString&)> findVisual;
    findVisual = [&](QQuickItem* parent, const QString& name) -> QQuickItem* {
        if (!parent) return nullptr;
        if (parent->objectName() == name) return parent;
        for (auto* child : parent->childItems()) if (auto* found = findVisual(child, name)) return found;
        return nullptr;
    };
    const auto clickItem = [&](QQuickItem* item, Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled() || item->width() <= 0 || item->height() <= 0) return false;
        const auto point = item->mapRectToScene(item->boundingRect()).center();
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier); QCoreApplication::sendEvent(window, &move);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, Qt::NoModifier); QCoreApplication::sendEvent(window, &press);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, Qt::NoModifier); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    const auto click = [&](const QString& name) { return clickItem(findVisual(window->contentItem(), name)); };
    const auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers); QCoreApplication::sendEvent(window, &press);
        QKeyEvent release(QEvent::KeyRelease, code, modifiers); QCoreApplication::sendEvent(window, &release);
    };
    const auto rowItem = [&](const QString& uri) -> QQuickItem* {
        for (int row = 0; row < projection->rowCount(); ++row) {
            if (projection->data(projection->index(row, 0), FolderModelShim::UriRole).toString() != uri) continue;
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, row));
            return item;
        }
        return nullptr;
    };
    const bool cut = qEnvironmentVariableIntValue("HICS_FM_TEST_PASTE_CUT") == 1;
    const auto source = qEnvironmentVariable("HICS_FM_TEST_PASTE_SOURCE");
    const auto target = qEnvironmentVariable("HICS_FM_TEST_PASTE_TARGET");
    if (source.isEmpty() || target.isEmpty()) { fail("missing private fixture URI"); return; }
    const auto asMode = qEnvironmentVariable("HICS_FM_TEST_AS");
    const bool into = qEnvironmentVariable("HICS_FM_TEST_PASTE_TRIGGER") == QStringLiteral("folder");
    if (paste.stage == 0) {
        auto* item = rowItem(source);
        if (!item) { tick(); return; }
        if (!clickItem(item) || !clickItem(item, Qt::RightButton)) { fail("source actual pointer/context"); return; }
        paste.stage = 1; tick(); return;
    }
    if (paste.stage == 1) {
        auto *sourceMenu = root->findChild<QObject*>("fileContextMenu");
        if (!sourceMenu || !sourceMenu->property("opened").toBool()) { tick(); return; }
        if (!click(cut ? QStringLiteral("cutFilesAction") : QStringLiteral("copyFilesAction"))) { tick(); return; }
        paste.stage = 2; tick(); return;
    }
    if (paste.stage == 2) {
        if (model->property("clipboardBusy").toBool()) { tick(); return; }
        const auto receipt = hics::ClipboardIntentTracker::instance().latest();
        if (!receipt || !hics::ClipboardIntentTracker::instance().ownsPublished(receipt)) { tick(); return; }
        const auto sourceBytes = QByteArray::fromPercentEncoding(QUrl(source).path(QUrl::FullyEncoded).toLatin1());
        if (::access(sourceBytes.constData(), F_OK) != 0) { fail("Copy/Cut removed source before Paste"); return; }
        const auto expectedPayload = (cut ? QByteArray("cut\n") : QByteArray("copy\n")) + source.toUtf8();
        if (receipt->payload[1] != expectedPayload) { fail("published raw URI/cut flag mismatch"); return; }
        if (into) {
            auto* prior = root->findChild<QObject*>("fileContextMenu");
            if (prior && prior->property("visible").toBool()) { tick(); return; }
            if (!clickItem(rowItem(target)) || !clickItem(rowItem(target), Qt::RightButton)) { tick(); return; }
            paste.stage = 4; tick(); return;
        }
        if (!click("editAddressButton")) { fail("actual address click"); return; }
        key(Qt::Key_A, Qt::ControlModifier);
        QInputMethodEvent text; text.setCommitString(target); QCoreApplication::sendEvent(window, &text);
        key(Qt::Key_Return);
        paste.stage = 3; tick(); return;
    }
    if (paste.stage == 3) {
        QString canonical;
        QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, canonical), Q_ARG(QString, model->property("location").toString()));
        if (canonical != target || model->property("busy").toBool() || model->property("refreshing").toBool()) { tick(); return; }
        auto* item = rowItem(qEnvironmentVariable("HICS_FM_TEST_PASTE_DECOY"));
        if (view->property("switching").toBool() || !item || !item->isVisible()) { tick(); return; }
        // The projection can publish the destination before the old delegate
        // has left the hit-test tree. Wait for the real selection to settle.
        if (model->property("selectedCount").toInt()!=1) {
            clickItem(item); tick(); return;
        }
        if (qEnvironmentVariable("HICS_FM_TEST_PASTE_TRIGGER") == QStringLiteral("context")) {
            if (!clickItem(item, Qt::RightButton)) { fail("destination context click"); return; }
            paste.stage = 4;
        } else { key(Qt::Key_V, Qt::ControlModifier); paste.stage = 5; }
        tick(); return;
    }
    if (paste.stage == 4) {
        auto* currentMenu = root->findChild<QObject*>("fileContextMenu");
        if ((into || !asMode.isEmpty()) && (!currentMenu || !currentMenu->property("opened").toBool())) { tick(); return; }
        if (!asMode.isEmpty()) {
            if (!click("PasteAsAction")) { tick(); return; }
            paste.stage = 9; tick(); return;
        }
        if (!click(into ? "pasteIntoFolderAction" : "pasteFilesAction")) { tick(); return; }
        paste.stage = 5; tick(); return;
    }
    if (paste.stage == 9) {
        auto *sub = root->findChild<QObject*>("PasteAsMenu");
        if (!sub || !sub->property("opened").toBool()) { tick(); return; }
        if (sub->property("count").toInt()!=3 || !click("paste"+asMode+"Action")) {
            fail("Paste As selection"); return;
        }
        paste.stage = 5; tick(); return;
    }
    if (paste.stage == 5) {
        // The driver independently checks committed disk/journal results. This gate
        // waits for the actual destination projection, never a success toast.
        auto* copy = root->findChild<QObject*>("copyJob");
        auto* job = root->findChild<QObject*>("pasteJob");
        if ((copy && copy->property("busy").toBool()) || (job && job->property("busy").toBool())) { tick(); return; }
        if (!qEnvironmentVariable("HICS_FM_TEST_COLLISION").isEmpty() && paste.decision < 5) {
            auto* dialog = root->findChild<QObject*>("copyDialog");
            if (!dialog || !dialog->property("opened").toBool()
                || dialog->property("conflictsLeft").toInt() != 1) { tick(); return; }
            auto* path = findVisual(window->contentItem(), "copyDestinationPath");
            if (!copy || !path || path->isEnabled() || dialog->property("canBrowse").toBool()
                || dialog->property("frozenTarget").toString().isEmpty()) {
                fail("paste lost its fixed target"); return;
            }
            const auto decisions = copy->property("conflictExceptions").toString();
            const bool keep = paste.decision == 2 || paste.decision == 4;
            if (decisions != (keep ? "[0]" : "[]") || dialog->property("defaultSkip").toBool() == keep) {
                qWarning() << "decision step" << paste.decision << "exceptions" << decisions
                           << "defaultSkip" << dialog->property("defaultSkip") << "last action" << paste.actionRect;
                window->grabWindow().save(m_output + ".decision.png");
                fail("wrong decision or unsafe default"); return;
            }
            if (paste.decision == 1 && dialog->property("currentSource").toInt() != 0) { tick(); return; }
            if (keep) {
                auto* outcome = findVisual(window->contentItem(), "copyComparisonOutcome");
                if (!outcome || !outcome->property("text").toString().contains(QStringLiteral("raw-\\xFF%# (2).bin"))) {
                    fail("lossy or incorrect numbered preview"); return;
                }
            }
            if (paste.decision == 4 && !window->grabWindow().save(m_output+".compare.png")) {
                fail("comparison capture"); return;
            }
            const char* actions[] = {"copyCompare", "copyPairDecision", "copyClearDecisions",
                                     "copyPairDecision", "copyStart"};
            // The comparison and reset buttons reflow when a decision changes.
            // Sample the rendered geometry before delivering exactly one click.
            auto* action = findVisual(window->contentItem(), actions[paste.decision]);
            if (paste.awaitingLayout || !action || !action->isVisible() || !action->isEnabled()) {
                tick(); return;
            }
            const auto rect = action->mapRectToScene(action->boundingRect());
            if (paste.renderedDecision != paste.decision || paste.actionRect != rect) {
                paste.actionRect = rect;
                paste.awaitingLayout = true;
                connect(window, &QQuickWindow::frameSwapped, this, [] {
                    paste.renderedDecision = paste.decision;
                    paste.awaitingLayout = false;
                }, static_cast<Qt::ConnectionType>(Qt::QueuedConnection | Qt::SingleShotConnection));
                window->update();
                tick(); return;
            }
            if (!clickItem(action)) { tick(); return; }
            ++paste.decision;
            tick(); return;
        }
        if (into) {
            const auto resultUri = QUrl(qEnvironmentVariable("HICS_FM_TEST_PASTE_RESULT"));
            const auto path = QByteArray::fromPercentEncoding(resultUri.path(QUrl::FullyEncoded).toLatin1());
            if (::access(path.constData(), F_OK) != 0) { tick(); return; }
            if (!rowItem(target) || model->property("location").toString() != QDir::homePath()) {
                fail("folder paste navigated away"); return;
            }
        } else if (!rowItem(qEnvironmentVariable("HICS_FM_TEST_PASTE_RESULT"))) { tick(); return; }
        if (cut) {
            if (hics::ClipboardIntentTracker::instance().active()) {
                qWarning() << "Cut consume diagnostic" << root->property("pasteCutReceipt")
                    << "reader receipt" << m_engine.rootContext()->contextProperty("fileClipboardReader").value<QObject*>()->property("lastReadReceipt")
                    << "job" << (job ? job->property("snapshot") : QVariant());
                fail("fully committed own Cut still active"); return;
            }
            // Qt drops its source synchronously but retains the old selected offer
            // until compositor selection(null). A local MIME getter is not an ACK.
            if (!paste.clearSynced) {
                if (!paste.clearBarrier) {
#if QT_CONFIG(wayland)
                    auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
                    if (!native || !native->display()) { fail("no native clear acknowledgement"); return; }
                    paste.clearBarrier = new hics::ClipboardBarrier(window);
                    connect(paste.clearBarrier, &hics::ClipboardBarrier::finished, window, [](bool success) {
                        if (!success) { finishSmoke(882); return; }
                        paste.clearSynced = true;
                    });
                    if (!paste.clearBarrier->start(native->display())) { fail("clear barrier start"); return; }
#else
                    fail("native Cut gate requires Wayland"); return;
#endif
                }
                tick(); return;
            }
            const auto* mime = QGuiApplication::clipboard()->mimeData();
            if (mime && !mime->formats().isEmpty() && !paste.retainedOfferRead) {
                // A clipboard manager may preserve URI bytes after clear. Verify
                // through the real selected offer that its replacement is Copy.
                if (!paste.retainedReader) {
                    paste.retainedReader = new hics::WaylandClipboardReader(window);
                    connect(paste.retainedReader, &hics::WaylandClipboardReader::ready, window, [source](const QStringList& uris, bool isCut) {
                        if (isCut || uris != QStringList{source}) { finishSmoke(883); return; }
                        paste.retainedOfferRead = true;
                        std::fprintf(stderr, "PASS clipboard manager retained URI as Copy after own Cut clear\n");
                    });
                    connect(paste.retainedReader, &hics::WaylandClipboardReader::failed, window, [](const QString& error) {
                        qWarning() << "FAIL retained clipboard offer" << error; finishSmoke(884);
                    });
                    if (!paste.retainedReader->read()) { fail("retained clipboard offer read start"); return; }
                }
                tick(); return;
            }
            std::fprintf(stderr, "PASS committed own Cut consumed exact clipboard receipt after native sync\n");
        }
        if (!cut && asMode!="Move") {
            auto* dialog = root->findChild<QObject*>("copyDialog");
            // opened becomes true after the enter transition, so the actual Close
            // click cannot land on a half-transparent moving popup.
            if (!dialog || !dialog->property("opened").toBool()) { tick(); return; }
            if (!click("copyCancel")) { fail("completed Copy Close action"); return; }
        }
        paste.stage = 7; tick(); return;
    }
    if (paste.stage == 7) {
        auto* dialog = root->findChild<QObject*>("copyDialog");
        // visible stays true through the exit transition. Capture the settled
        // destination only after Qt has completed closing the popup.
        if (dialog && dialog->property("visible").toBool()) { tick(); return; }
        for (const auto* name : {"fileContextMenu", "treeContextMenu", "backgroundContextMenu"}) {
            const auto* menu = root->findChild<QObject*>(name);
            if (menu && menu->property("visible").toBool()) { tick(); return; }
        }
        paste.grab = window->contentItem()->grabToImage();
        if (!paste.grab) { fail("visual capture"); return; }
        connect(paste.grab.data(), &QQuickItemGrabResult::ready, this, [this] {
            if (!paste.grab->image().save(m_output)) { finishSmoke(881); return; }
            std::fprintf(stderr, "PASS actual GUI Paste pointer publication, native reader, destination action and projection\n");
            finishSmoke(0);
        });
        paste.stage = 6; return;
    }
    return;
}
