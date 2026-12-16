// Included inside SmokeProbe::check. Only private driver-created fixtures are used.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FOREIGN_PASTE") == 1) {
    struct ForeignPasteSmoke { int stage = -2; QElapsedTimer elapsed; QSharedPointer<QQuickItemGrabResult> grab; QProcess* peer = nullptr; QByteArray buffer; bool active = false; bool entered = false; bool published = false; bool quitting = false; std::shared_ptr<const hics::ClipboardIntent> ownCut; };
    static ForeignPasteSmoke paste;
    if (!paste.elapsed.isValid()) paste.elapsed.start();
    const auto fail = [&](const char* why) {
        qWarning() << "FAIL foreign GUI Paste stage" << paste.stage << why;
        if (paste.peer && paste.peer->state() != QProcess::NotRunning) {
            QObject::connect(paste.peer, &QProcess::finished, this, [] { QCoreApplication::exit(880); });
            paste.peer->kill();
        } else QCoreApplication::exit(880);
    };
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
    if (paste.stage == -2) {
        auto* item = rowItem(source);
        if (!item) { tick(); return; }
        if (!clickItem(item)) { fail("source row click before own Cut"); return; }
        key(Qt::Key_X, Qt::ControlModifier);
        paste.stage = -1; tick(); return;
    }
    if (paste.stage == -1) {
        auto& tracker = hics::ClipboardIntentTracker::instance();
        const auto receipt = tracker.latest();
        auto* item = rowItem(source);
        if (model->property("clipboardBusy").toBool() || !receipt || !tracker.ownsPublished(receipt)
            || !tracker.active() || !item || !item->property("cutPending").toBool()) { tick(); return; }
        if (tracker.cutUris() != QStringList{source} || receipt->payload[1] != QByteArray("cut\n") + source.toUtf8()) {
            fail("actual own Cut exact raw URI mismatch"); return;
        }
        paste.ownCut = receipt;
        std::fprintf(stderr, "PASS foreign GUI prelude actual own Cut exact source and visible cut state\n");
        paste.stage = 0; tick(); return;
    }
    if (paste.stage == 0) {
        paste.peer = new QProcess(window);
        paste.peer->setObjectName(QStringLiteral("foreignPastePeer"));
        // Independent of check()/activation: unmapping the application must not
        // suppress the deadline or destroy a running child on smoke timeout.
        QTimer::singleShot(15000, paste.peer, [] {
            if (paste.peer->state() != QProcess::NotRunning) {
                qWarning("FAIL foreign GUI Paste: peer/workflow deadline");
                paste.peer->kill();
            }
        });
        auto environment = QProcessEnvironment::systemEnvironment();
        environment.insert("LD_LIBRARY_PATH", qEnvironmentVariable("HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"));
        environment.remove("QT_QPA_PLATFORM_PLUGIN_PATH");
        environment.remove("QT_PLUGIN_PATH");
        paste.peer->setProcessEnvironment(environment);
        const auto send = [](QJsonObject command) {
            paste.peer->write(QJsonDocument(command).toJson(QJsonDocument::Compact) + '\n');
        };
        QObject::connect(paste.peer, &QProcess::readyReadStandardOutput, this, [window, source, cut, send] {
            paste.buffer.append(paste.peer->readAllStandardOutput());
            if (paste.buffer.size() > 65536) { paste.peer->kill(); return; }
            while (paste.buffer.contains('\n')) {
                const auto end = paste.buffer.indexOf('\n');
                const auto event = QJsonDocument::fromJson(paste.buffer.left(end)).object();
                paste.buffer.remove(0, end + 1);
                qInfo().noquote() << "foreign paste peer event:" << QJsonDocument(event).toJson(QJsonDocument::Compact);
                if (event.value("ready").toBool()) {
                    if (!event.value("nativePointerEnterEvents").toBool() || event.value("hicsClipboardExtension").toBool(true) || event.value("platform").toString() != "wayland"
                        || event.value("pid").toInteger() == QCoreApplication::applicationPid()) {
                        paste.peer->kill(); return;
                    }
                    send({{"op", "show"}});
                }
                if (event.contains("active")) {
                    paste.active = event.value("active").toBool();
                    if (paste.active && !paste.published) window->hide();
                }
                if (event.value("pointerEntered").toBool()) paste.entered = true;
                if (paste.active && paste.entered && !paste.published) {
                    paste.published = true;
                    const auto encoded = [](QByteArray bytes) { return QString::fromLatin1(bytes.toBase64()); };
                    send({{"op", "publish"}, {"formats", QJsonObject{
                        {"text/uri-list", encoded(source.toUtf8() + "\r\n")},
                        {"x-special/gnome-copied-files", encoded((cut ? "cut\n" : "copy\n") + source.toUtf8() + "\n")},
                        {"application/x-kde-cutselection", encoded(cut ? "1" : "0")}}}});
                }
                if (event.value("published").toBool()) send({{"op", "hide"}});
                if (event.value("hidden").toBool()) { window->show(); window->requestActivate(); paste.stage = 2; }
            }
        });
        QObject::connect(paste.peer, &QProcess::readyReadStandardError, this, [] {
            qWarning().noquote() << "foreign paste peer stderr:" << paste.peer->readAllStandardError();
        });
        QObject::connect(paste.peer, &QProcess::errorOccurred, this, [](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart) QCoreApplication::exit(884);
        });
        QObject::connect(paste.peer, &QProcess::finished, this, [](int status, QProcess::ExitStatus exit) {
            if (!paste.quitting || status || exit != QProcess::NormalExit) QCoreApplication::exit(885);
            else {
                std::fprintf(stderr, "%s\n", qEnvironmentVariableIsSet("HICS_TEST_UNSUPPORTED_PASTE")
                    ? "PASS foreign GUI unsupported runtime visibly rejected"
                    : "PASS foreign GUI Paste stock peer, real native offer, user action and projection");
                QCoreApplication::exit(0);
            }
        });
        paste.peer->setProgram(qEnvironmentVariable("HICS_FM_FOREIGN_PASTE_PEER"));
        paste.stage = 1;
        paste.peer->start(); tick(); return;
    }
    if (paste.stage == 1) { tick(); return; }
    if (paste.stage == 2) {
        auto& tracker = hics::ClipboardIntentTracker::instance();
        if (tracker.active() || !paste.ownCut || paste.ownCut->status != hics::ClipboardIntent::Failed) { tick(); return; }
        auto* oldSourceRow = rowItem(source);
        if (!oldSourceRow || oldSourceRow->property("cutPending").toBool()) { tick(); return; }
        std::fprintf(stderr, "PASS foreign GUI real compositor owner loss cleared own Cut before Paste\n");
        const auto sourceBytes = QByteArray::fromPercentEncoding(QUrl(source).path(QUrl::FullyEncoded).toLatin1());
        if (::access(sourceBytes.constData(), F_OK) != 0) { fail("foreign publisher removed source before Paste"); return; }
        if (!click("editAddressButton")) { fail("actual address click"); return; }
        key(Qt::Key_A, Qt::ControlModifier);
        QInputMethodEvent text; text.setCommitString(target); QCoreApplication::sendEvent(window, &text);
        key(Qt::Key_Return);
        paste.stage = 3; tick(); return;
    }
    if (paste.stage == 3 || paste.stage == 4) {
        if (hics::ClipboardIntentTracker::instance().active()) { fail("foreign offer revived own Cut state"); return; }
        const auto sourceBytes = QByteArray::fromPercentEncoding(QUrl(source).path(QUrl::FullyEncoded).toLatin1());
        const auto resultUri = qEnvironmentVariable("HICS_FM_TEST_PASTE_RESULT");
        const auto resultBytes = QByteArray::fromPercentEncoding(QUrl(resultUri).path(QUrl::FullyEncoded).toLatin1());
        if (::access(sourceBytes.constData(), F_OK) != 0 || ::access(resultBytes.constData(), F_OK) == 0) {
            fail("disk changed before actual Paste action"); return;
        }
    }
    if (paste.stage == 3) {
        QString canonical;
        QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, canonical), Q_ARG(QString, model->property("location").toString()));
        if (canonical != target || model->property("busy").toBool() || model->property("refreshing").toBool()) { tick(); return; }
        auto* item = rowItem(qEnvironmentVariable("HICS_FM_TEST_PASTE_DECOY"));
        if (!clickItem(item)) { tick(); return; }
        if (qEnvironmentVariable("HICS_FM_TEST_PASTE_TRIGGER") == QStringLiteral("context")) {
            if (!clickItem(item, Qt::RightButton)) { fail("destination context click"); return; }
            paste.stage = 4;
        } else { key(Qt::Key_V, Qt::ControlModifier); paste.stage = 5; }
        tick(); return;
    }
    if (paste.stage == 4) {
        if (!click("pasteFilesAction")) { tick(); return; }
        paste.stage = 5; tick(); return;
    }
    if (paste.stage == 5) {
        // The driver independently checks committed disk/journal results. This gate
        // waits for the actual destination projection, never a success toast.
        auto* copy = root->findChild<QObject*>("copyJob");
        auto* job = root->findChild<QObject*>("pasteJob");
        if ((copy && copy->property("busy").toBool()) || (job && job->property("busy").toBool())) { tick(); return; }
        if (qEnvironmentVariableIsSet("HICS_TEST_UNSUPPORTED_PASTE")) {
            auto* error=root->findChild<QQuickItem*>("trashErrorLabel");
            if (!error || !error->isVisible() || error->width()<=0 || error->height()<=0) { tick();return; }
            if (!error->property("text").toString().contains("native clipboard support") ||
                rowItem(qEnvironmentVariable("HICS_FM_TEST_PASTE_RESULT"))) {fail("wrong rejection");return;}
            paste.stage=7; tick(); return;
        }
        if (!rowItem(qEnvironmentVariable("HICS_FM_TEST_PASTE_RESULT"))) { tick(); return; }
        if (!cut) {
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
            if (!paste.grab->image().save(m_output)) { paste.peer->kill(); return; }
            paste.quitting = true;
            paste.peer->write("{\"op\":\"quit\"}\n");
            QTimer::singleShot(1000, paste.peer, [] { if (paste.peer->state() != QProcess::NotRunning) paste.peer->kill(); });
        });
        paste.stage = 6; return;
    }
    return;
}
