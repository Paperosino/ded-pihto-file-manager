// Actual application field/input path. Python owns the independent disk/journal oracle.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILENAME_PASTE") == 1) {
    struct FilenamePasteSmoke {
        int stage = 0, barrierStage = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 5700000;
        bool connected = false, wake = false, dispatching = false;
        QElapsedTimer deadline;
        QPointer<QObject> owner, menu;
        QPointer<QQuickItem> field;
        QSharedPointer<QQuickItemGrabResult> grab;
        QJsonArray receipt, steps;
        QString initial;
        int initialStart = -1, initialEnd = -1;
    };
    static FilenamePasteSmoke p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frame; }, Qt::QueuedConnection);
    }
    if (!p.wake && p.stage >= 0) {
        p.wake = true;
        QTimer::singleShot(20, this, [this] { p.wake = false; check(); });
    }
    if (p.dispatching || p.stage < 0) return;
    QScopedValueRollback<bool> dispatch(p.dispatching, true);
    auto fail = [&](const char* why) {
        qWarning() << "filename-paste stage" << p.stage << why << "focus" << window->activeFocusItem();
        // Read-only fail-only state. Never inspect ContextMenu.menu's deferred
        // getter here: diagnostics must not instantiate or open a menu.
        auto objectValue = [](const QVariant& value) -> QObject* {
            if (auto* node = value.value<QObject*>()) return node;
            return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
        };
        auto* pane = root->findChild<QQuickItem*>("folderView");
        auto* liveOwner = pane ? objectValue(pane->property("activeDirectoryModel")) : nullptr;
        auto* liveViewport = pane ? qobject_cast<QQuickItem*>(objectValue(pane->property("renameViewport"))) : nullptr;
        auto* liveField = pane ? pane->findChild<QQuickItem*>("newFolderName") : nullptr;
        auto* liveEditor = pane ? pane->findChild<QObject*>("newFolderEditor") : nullptr;
        auto* focus = window->activeFocusItem();
        QJsonObject detail{{"stage", p.stage}, {"reason", QString::fromLatin1(why)},
            {"elapsedMs", qint64(p.deadline.elapsed())}, {"frame", qint64(p.frame)},
            {"case", qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_CASE")},
            {"requestedView", qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_VIEW", "details")},
            {"expectedSource", qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_SOURCE")},
            {"expectedTarget", qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_TARGET")},
            {"fontsReady", root->property("fontsReady").toBool()}, {"windowActive", window->isActive()},
            {"ownerIsFrozen", liveOwner == p.owner}, {"fieldIsFrozen", liveField == p.field},
            {"frozenSourceReceipt", p.receipt}, {"steps", p.steps},
            {"focusName", focus ? focus->objectName() : QString()},
            {"focusClass", focus ? QString::fromLatin1(focus->metaObject()->className()) : QString()},
            {"viewportClass", liveViewport ? QString::fromLatin1(liveViewport->metaObject()->className()) : QString()},
            {"viewportName", liveViewport ? liveViewport->objectName() : QString()},
            {"viewportCurrentIndex", liveViewport ? liveViewport->property("currentIndex").toInt() : -1},
            {"viewportVisible", liveViewport && liveViewport->isVisible()},
            {"viewportSize", liveViewport ? QJsonArray{liveViewport->width(), liveViewport->height()} : QJsonArray()}};
        for (const auto* property : {"mode", "switching", "currentIndex", "newFolderEditing", "renamingEntry", "renameTargetUri", "entryEditSourceSnapshot", "externalInputRevision"})
            detail.insert(QStringLiteral("pane.") + QString::fromLatin1(property), pane ? QJsonValue::fromVariant(pane->property(property)) : QJsonValue());
        for (const auto* property : {"count", "busy", "refreshing", "sorting", "creatingDirectory", "creationError", "renameEscaped", "location", "error"})
            detail.insert(QStringLiteral("owner.") + QString::fromLatin1(property), liveOwner ? QJsonValue::fromVariant(liveOwner->property(property)) : QJsonValue());
        for (const auto* property : {"text", "cursorPosition", "selectionStart", "selectionEnd", "selectedText", "canUndo", "canRedo", "readOnly", "inputMethodComposing"})
            detail.insert(QStringLiteral("field.") + QString::fromLatin1(property), liveField ? QJsonValue::fromVariant(liveField->property(property)) : QJsonValue());
        for (const auto* property : {"pasteRejected", "nativeMenuVisible", "continuationPending", "inputRevision"})
            detail.insert(QStringLiteral("editor.") + QString::fromLatin1(property), liveEditor ? QJsonValue::fromVariant(liveEditor->property(property)) : QJsonValue());
        QVariant selected;
        if (pane) QMetaObject::invokeMethod(pane, "selectionSourcesJson", Q_RETURN_ARG(QVariant, selected));
        detail.insert("selected", QJsonDocument::fromJson(selected.toString().toUtf8()).array());
        auto* liveActivation = root->findChild<QObject*>("fileActivation");
        detail.insert("activationOwnerPresent", objectValue(root->property("activationDirectoryModel")) != nullptr);
        for (const auto* property : {"preparationError", "portalError", "preparing", "needsChoice", "portalBusy"})
            detail.insert(QStringLiteral("activation.") + QString::fromLatin1(property), liveActivation ? QJsonValue::fromVariant(liveActivation->property(property)) : QJsonValue());
        QJsonArray rows;
        if (liveOwner) for (int row = 0; row < qMin(64, liveOwner->property("count").toInt()); ++row) {
            QString receipt;
            QMetaObject::invokeMethod(liveOwner, "rowSourceSnapshot", Q_RETURN_ARG(QString, receipt), Q_ARG(int, row));
            rows.append(QJsonObject{{"row", row}, {"receipt", QJsonDocument::fromJson(receipt.toUtf8()).array()}});
        }
        detail.insert("rows", rows);
        const auto bytes = QJsonDocument(detail).toJson(QJsonDocument::Compact);
        qWarning().noquote() << "filename-paste failure detail" << bytes;
        const auto output = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT");
        if (!output.isEmpty()) {
            QFile file(output + ".failure.json");
            if (file.open(QIODevice::WriteOnly)) file.write(QJsonDocument(detail).toJson());
        }
        p.stage = -1; QCoreApplication::exit(917);
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline (including external precommit oracle)"); return; }
    if (p.stage == 90) return;
    auto object = [](const QVariant& value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* owner = view ? object(view->property("activeDirectoryModel")) : nullptr;
    if (!view || !owner) { fail("missing live pane/owner"); return; }
    auto* viewport = qobject_cast<QQuickItem*>(object(view->property("renameViewport")));
    auto* field = view->findChild<QQuickItem*>("newFolderName");
    auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
    const QString scenario = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_CASE");
    const QString source = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_SOURCE");
    const QString target = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_TARGET");
    const QString expected = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_EXPECTED");
    const QString payload = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_PAYLOAD");
    const QString output = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT");
    const bool raw = scenario == "raw-menu";
    const QString requestedView = qEnvironmentVariable("HICS_FM_TEST_FILENAME_PASTE_VIEW", "details");
    const QString expectedMode = requestedView == "icons" ? QStringLiteral("icons") : QStringLiteral("list");
    auto* activation = root->findChild<QObject*>("fileActivation");
    if (!activation || !activation->property("preparationError").isValid() || !activation->property("portalError").isValid()) {
        fail("real FileActivation diagnostic properties unavailable"); return;
    }
    // A filename-edit fixture must never activate a file. In addition to error
    // strings, the root's retained activation owner catches an attempt even if
    // it completed or was cancelled between frames.
    if (object(root->property("activationDirectoryModel")) || activation->property("preparing").toBool()
        || activation->property("needsChoice").toBool() || activation->property("portalBusy").toBool()
        || !activation->property("preparationError").toString().isEmpty()
        || !activation->property("portalError").toString().isEmpty()) {
        fail("unexpected file activation during filename input fixture"); return;
    }
    if (!root->property("fontsReady").toBool() || owner->property("busy").toBool()
        || owner->property("refreshing").toBool() || owner->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    auto ready = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto selection = [&] {
        QVariant value;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value));
        return QJsonDocument::fromJson(value.toString().toUtf8()).array();
    };
    auto currentUri = [&] {
        QString uri;
        QMetaObject::invokeMethod(owner, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, view->property("currentIndex").toInt()));
        return uri;
    };
    auto frozen = [&] {
        return QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array();
    };
    auto intact = [&] {
        return view->property("mode").toString() == expectedMode && owner == p.owner && field && field == p.field && editor
            && view->property("newFolderEditing").toBool()
            && view->property("renameTargetUri").toString() == source
            && selection() == p.receipt && frozen() == p.receipt && currentUri() == source
            && viewport && view->property("currentIndex").toInt() == viewport->property("currentIndex").toInt()
            && !owner->property("creatingDirectory").toBool();
    };
    auto snapshot = [&](const char* label) {
        QJsonObject result{{"label", QString::fromLatin1(label)}, {"mode", view->property("mode").toString()},
            {"preparationError", activation->property("preparationError").toString()},
            {"portalError", activation->property("portalError").toString()},
            {"paneCurrentIndex", view->property("currentIndex").toInt()},
            {"viewportCurrentIndex", viewport ? viewport->property("currentIndex").toInt() : -1},
            {"activationOwnerPresent", object(root->property("activationDirectoryModel")) != nullptr}, {"sourceReceipt", selection()},
            {"frozenReceipt", frozen()}, {"target", view->property("renameTargetUri").toString()},
            {"editorOpen", view->property("newFolderEditing").toBool()}, {"currentUri", currentUri()},
            {"error", owner->property("creationError").toString()},
            {"pasteRejected", editor && editor->property("pasteRejected").toBool()}};
        for (const auto* property : {"text", "cursorPosition", "selectionStart", "selectionEnd", "selectedText", "canUndo", "canRedo", "readOnly"})
            result.insert(QString::fromLatin1(property), field ? QJsonValue::fromVariant(field->property(property)) : QJsonValue());
        return result;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers), release(QEvent::KeyRelease, code, modifiers);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto visibleRect = [&](QQuickItem* item) {
        if (!item) return QRectF();
        QRectF rect = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()))
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(parent->mapRectToScene(QRectF(0, 0, parent->width(), parent->height())));
        return rect;
    };
    auto click = [&](QQuickItem* item, Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto rect = visibleRect(item);
        if (rect.isEmpty()) return false;
        const auto point = rect.center();
        for (const auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, window->mapToGlobal(point), type == QEvent::MouseMove ? Qt::NoButton : button,
                type == QEvent::MouseButtonPress ? button : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto capture = [&](const QString& suffix, int next) {
        p.stage = 90;
        p.grab = window->contentItem()->grabToImage();
        if (!p.grab) { fail("capture unavailable"); return; }
        connect(p.grab.data(), &QQuickItemGrabResult::ready, this, [output, suffix, next] {
            const bool saved = p.grab->saveToFile(output + suffix); p.grab.clear();
            if (!saved) { p.stage = -1; QCoreApplication::exit(918); return; }
            p.stage = next;
        });
    };
    auto write = [&](const QString& suffix, const QJsonObject& value) {
        QFile file(output + suffix);
        return file.open(QIODevice::WriteOnly) && file.write(QJsonDocument(value).toJson()) > 0;
    };
    if (!ready()) return;
    if (p.stage == 0) {
        if (!viewport) return;
        if (requestedView != "icons" && requestedView != "details") { fail("unsupported requested test view"); return; }
        if (view->property("mode").toString() != "list" || owner->property("count").toInt() < 5) {
            fail("fresh initial List fixture precondition"); return;
        }
        // Focus the semantic viewport background, never a source row. Two rapid
        // clicks on row zero would be an unintended double-click activation.
        const auto scenePoint = visibleRect(viewport).center();
        const auto local = viewport->mapFromScene(scenePoint);
        int hit = -2;
        if (visibleRect(viewport).isEmpty() || !QMetaObject::invokeMethod(viewport, "indexAt", Q_RETURN_ARG(int, hit),
            Q_ARG(qreal, local.x() + viewport->property("contentX").toReal()),
            Q_ARG(qreal, local.y() + viewport->property("contentY").toReal())) || hit != -1) {
            fail("initial viewport center must be semantic background"); return;
        }
        if (!click(viewport)) { fail("initial semantic background pointer input unavailable"); return; }
        key(requestedView == "icons" ? Qt::Key_1 : Qt::Key_2, Qt::ControlModifier); p.stage = 1; return;
    }
    if (p.stage == 1) {
        if (!viewport || view->property("mode").toString() != expectedMode) return;
        QQuickItem* item = nullptr;
        for (int row = 0; row < owner->property("count").toInt(); ++row) {
            QString receipt;
            QMetaObject::invokeMethod(owner, "rowSourceSnapshot", Q_RETURN_ARG(QString, receipt), Q_ARG(int, row));
            const auto values = QJsonDocument::fromJson(receipt.toUtf8()).array();
            if (values.size() == 1 && values[0].toObject().value("uri").toString() == source) {
                QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, row)); break;
            }
        }
        if (!item || item->property("renameAnchorUri").toString() != source || !click(item)) { fail("source live delegate missing"); return; }
        p.stage = 2; return;
    }
    if (p.stage == 2) {
        p.receipt = selection(); p.owner = owner;
        if (view->property("mode").toString() != expectedMode || currentUri() != source
            || !viewport || view->property("currentIndex").toInt() != viewport->property("currentIndex").toInt()
            || p.receipt.size() != 1 || p.receipt[0].toObject().value("uri").toString() != source
            || !p.receipt[0].toObject().value("identity").isObject()) { fail("source identity receipt mismatch"); return; }
        key(Qt::Key_F2); p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!field || !field->hasActiveFocus() || !editor) return;
        p.field = field;
        if (!intact()) { fail("F2 not bound to immutable source"); return; }
        p.initial = field->property("text").toString();
        p.initialStart = field->property("selectionStart").toInt(); p.initialEnd = field->property("selectionEnd").toInt();
        if (p.initialStart != 0 || p.initialEnd != p.initial.lastIndexOf('.')
            || owner->property("renameEscaped").toBool() != raw) { fail("initial basename/extension or byte-mode precondition"); return; }
        p.steps.append(snapshot("initial F2"));
        hics::FilenameClipboardReader::publishText(raw ? QStringLiteral("\\xF") : payload);
        if (raw) {
            if (!click(field, Qt::RightButton)) { fail("raw actual context menu request unavailable"); return; }
            p.stage = 4;
        } else {
            key(scenario == "newline-ctrlv" ? Qt::Key_V : Qt::Key_Insert,
                scenario == "newline-ctrlv" ? Qt::ControlModifier : Qt::ShiftModifier);
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_FILENAME_PENDING_POINTER") == 1) {
                auto* confirm = editor->findChild<QQuickItem*>("createFolderConfirm");
                if (!field->property("filenameClipboardPending").toBool() || !confirm
                    || !confirm->isVisible() || confirm->isEnabled()) {
                    fail("pending pointer precondition: visible disabled confirmation required"); return;
                }
                // Bypass the ordinary click helper: disabled targets still receive
                // window-level pointer input before Qt resolves item admission.
                const auto point = visibleRect(confirm).center();
                for (const auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                    QMouseEvent event(type, point, window->mapToGlobal(point),
                        type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                        type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
                    event.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &event);
                }
                if (!intact() || !field->property("filenameClipboardPending").toBool()
                    || !field->hasActiveFocus() || field->property("text").toString() != p.initial) {
                    fail("disabled confirmation pointer cancelled paste or admitted stale draft"); return;
                }
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_FILENAME_PENDING_POINTER") == 1) {
                // Supersede the cancelled read in the same stack; its deferred
                // busy-clear must not enable confirmation for this newer read.
                key(scenario == "newline-ctrlv" ? Qt::Key_V : Qt::Key_Insert,
                    scenario == "newline-ctrlv" ? Qt::ControlModifier : Qt::ShiftModifier);
                auto* policy = editor->findChild<hics::FilenamePastePolicy*>();
                if (!policy) { fail("actual filename policy unavailable"); return; }
                QCoreApplication::sendPostedEvents(policy, QEvent::MetaCall);
                if (!field->property("filenameClipboardPending").toBool()) {
                    fail("old cancellation cleared newer pending paste admission"); return;
                }
            }
            // Same-stack input before the queued reader can finish: neither
            // confirmation nor a modifier may commit the previous draft.
            for (const auto pendingKey : {Qt::Key_Return, Qt::Key_Enter, Qt::Key_Tab, Qt::Key_Backtab}) {
                key(pendingKey, pendingKey == Qt::Key_Backtab ? Qt::ShiftModifier : Qt::NoModifier);
                if (!intact() || owner->property("creatingDirectory").toBool()
                    || !field->hasActiveFocus() || field->property("text").toString() != p.initial) {
                    fail("pending paste confirmation changed source/draft/focus"); return;
                }
            }
            p.steps.append(snapshot("pending paste confirmations refused"));
            p.stage = 8;
        }
        return;
    }
    if (p.stage == 4 || p.stage == 7) {
        if (!intact()) { fail("menu request changed source/editor"); return; }
        QObject* menu = editor ? object(editor->property("textMenuInstance")) : nullptr;
        if (!menu || !menu->property("visible").toBool() || !menu->property("opened").toBool()) return;
        p.menu = menu;
        QQuickItem* paste = nullptr;
        for (int index = 0; index < menu->property("count").toInt(); ++index) {
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index));
            if (item && item->objectName() == "renameTextPasteAction") paste = item;
        }
        if (!click(paste)) { fail("actual enabled text-menu Paste unavailable"); return; }
        p.stage = p.stage == 4 ? 5 : 8; return;
    }
    if (p.stage == 5) {
        if (p.menu && p.menu->property("visible").toBool()) return;
        auto* error = editor ? editor->findChild<QQuickItem*>("filenamePasteError") : nullptr;
        if (!intact() || field->property("text").toString() != p.initial
            || field->property("selectionStart").toInt() != p.initialStart
            || field->property("selectionEnd").toInt() != p.initialEnd
            || field->property("canUndo").toBool() != p.steps[0].toObject().value("canUndo").toBool()
            || field->property("canRedo").toBool() != p.steps[0].toObject().value("canRedo").toBool()
            || !editor->property("pasteRejected").toBool() || !error || !error->isVisible()
            || error->property("text").toString().isEmpty()) { fail("malformed escape must retain draft/selection and show inline error"); return; }
        p.steps.append(snapshot("malformed menu paste refused")); capture(".invalid.png", 6); return;
    }
    if (p.stage == 6) {
        hics::FilenameClipboardReader::publishText(payload);
        if (!click(field, Qt::RightButton)) { fail("second actual menu request unavailable"); return; }
        p.stage = 7; return;
    }
    if (p.stage == 8) {
        if (p.menu && p.menu->property("visible").toBool()) return;
        if (!intact() || !field->hasActiveFocus() || field->property("text").toString() != expected
            || editor->property("pasteRejected").toBool()) { fail("paste output/extension/frozen source mismatch"); return; }
        if (scenario == "cap-shift-insert" && (field->property("selectionStart").toInt() != 0
            || field->property("selectionEnd").toInt() != expected.lastIndexOf('.'))) { fail("truncated insertion highlight missing"); return; }
        p.steps.append(snapshot("paste result")); key(Qt::Key_Z, Qt::ControlModifier); p.stage = 9; return;
    }
    if (p.stage == 9) {
        if (!intact() || field->property("text").toString() != p.initial) { fail("actual CtrlZ must restore original name in one step"); return; }
        p.steps.append(snapshot("Undo"));
        // No selectAll is needed between Undo and Redo; later CtrlA callers must
        // use NewFolderEditor's public deselect→selectAll recovery helper.
        key(Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier); p.stage = 10; return;
    }
    if (p.stage == 10) {
        if (!intact() || field->property("text").toString() != expected) { fail("actual Redo must restore pasted draft"); return; }
        p.steps.append(snapshot("Redo")); capture(".precommit.png", 11); return;
    }
    if (p.stage == 11) {
        if (!intact() || field->property("text").toString() != expected) { fail("external oracle wait lost draft/source"); return; }
        if (!QFile::exists(output + ".precommit.json")) {
            if (!write(".precommit.json", QJsonObject{{"case", scenario}, {"view", requestedView}, {"mode", view->property("mode").toString()}, {"sourceReceipt", p.receipt}, {"steps", p.steps},
                {"snapshot", snapshot("before external confirmation")}})) { fail("precommit evidence write failed"); return; }
        }
        if (!QFile::exists(output + ".confirm")) return;
        key(Qt::Key_Return); p.stage = 12; return;
    }
    if (p.stage == 12) {
        if (owner->property("creatingDirectory").toBool() || view->property("newFolderEditing").toBool()) return;
        const auto selected = selection();
        if (owner != p.owner || !viewport
            || view->property("currentIndex").toInt() != viewport->property("currentIndex").toInt()
            || !owner->property("creationError").toString().isEmpty() || selected.size() != 1
            || currentUri() != target || selected[0].toObject().value("uri").toString() != target
            || selected[0].toObject().value("identity") != p.receipt[0].toObject().value("identity")) { fail("confirmed rename selection/identity/result mismatch"); return; }
        capture(".result.png", 13); return;
    }
    if (p.stage == 13) {
        if (!write(".json", QJsonObject{{"case", scenario}, {"view", requestedView}, {"mode", view->property("mode").toString()}, {"sourceReceipt", p.receipt}, {"steps", p.steps}, {"selected", selection()},
            {"confirmed", QFile::exists(output + ".confirm")}, {"editorOpen", view->property("newFolderEditing").toBool()},
            {"currentUri", currentUri()}, {"paneCurrentIndex", view->property("currentIndex").toInt()},
            {"viewportCurrentIndex", viewport ? viewport->property("currentIndex").toInt() : -1}})) { fail("result evidence write failed"); return; }
        std::fprintf(stderr, "PASS: filename paste case=%s actual F2/paste/Undo/Redo/Enter and frozen source\n", qPrintable(scenario));
        p.stage = -1; QCoreApplication::exit(0); return;
    }
    return;
}
