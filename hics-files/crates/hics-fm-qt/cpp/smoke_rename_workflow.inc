// Real window key/pointer input. The parent Python process owns the disk/journal oracle.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_WORKFLOW") == 1) {
    struct RenameWorkflowProbe {
        int stage = 0, barrierStage = -1, revealWheels = 0, sourceRevealIndex = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 2100000;
        bool connected = false, dispatching = false, wakePending = false;
        bool repeatConnected = false, repeatPendingSeen = false, repeatLateInjected = false;
        bool cancelLateInjected = false, sourceEndSent = false;
        bool rapidInputSameDispatch = false;
        QElapsedTimer deadline;
        QPointer<QObject> owner;
        QPointer<QQuickItem> field;
        QSharedPointer<QQuickItemGrabResult> failureGrab;
        QJsonArray before, receipt, sourceRevealRows;
        QJsonObject neighborReceipt;
        QJsonObject preArmSnapshot;
        QJsonObject galleryRenameGeometry;
        QJsonArray galleryScrollStates;
        int galleryScrollWheels = 0;
        QRectF galleryOriginalNameRect;
        QJsonObject lateWindow;
        QJsonObject lateTypeAdmission, lateTypeFirstError;
        QJsonObject completionAdmission, firstCompletionFrame;
        bool completionFrameArmed = false;
        quint64 completionBarrier = 0;
        QJsonArray pointerEvents;
        QPointer<QObject> contextMenu;
        bool contextMenuObserved = false;
        bool textMenuCaptured = false;
        int menuStep = 0;
        QJsonArray menuActions;
        QJsonObject invalidRepeatFirst;
        bool invalidRepeatInjected = false;
        bool filterPublicationConnected = false, filterPublicationObserved = false;
        quint64 filterPublicationFrame = 0;
        QJsonObject filterPublication, retainedVisibleRow, contextMenuClosing;
        bool filterClearInjected = false;
        QJsonObject clearPublication, clearedVisibleRow;
        bool emptyRangeDisabledSeen = false, nonEmptyRangeEnabledSeen = false;
        bool keyboardSelectionSameDispatch = false;
        QJsonObject keyboardAfterUndo;
        QString neighbor;
    };
    static RenameWorkflowProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frame; }, Qt::QueuedConnection);
    }
    if (!p.wakePending && p.stage >= 0) {
        p.wakePending = true;
        QTimer::singleShot(20, this, [this] { p.wakePending = false; check(); });
    }
    if (p.dispatching || p.stage < 0) return;
    QScopedValueRollback<bool> dispatchGuard(p.dispatching, true);
    auto pointerState = [&] {
        auto* pane = root->findChild<QQuickItem*>("folderView");
        auto* editor = pane ? pane->findChild<QObject*>("newFolderEditor") : nullptr;
        auto* name = pane ? pane->findChild<QQuickItem*>("newFolderName") : nullptr;
        auto intent = [&](const char* property) {
            const auto raw = pane ? pane->property(property) : QVariant();
            if (raw.canConvert<QJSValue>()) {
                const auto value = raw.value<QJSValue>();
                return QJsonObject{{"present", value.isObject() && !value.isNull()},
                    {"inputRevision", QJsonValue::fromVariant(value.property("inputRevision").toVariant())}};
            }
            const auto values = raw.toMap();
            return QJsonObject{{"present", !values.isEmpty()},
                {"inputRevision", QJsonValue::fromVariant(values.value("inputRevision"))}};
        };
        auto* focusWindow = QGuiApplication::focusWindow();
        return QJsonObject{{"windowActive", window->isActive()}, {"focusWindowIsWindow", focusWindow == window},
            {"focusWindow", focusWindow ? focusWindow->objectName() : QString()},
            {"inputIntentRevision", QJsonValue::fromVariant(root->property("inputIntentRevision"))},
            {"externalInputRevision", pane ? QJsonValue::fromVariant(pane->property("externalInputRevision")) : QJsonValue()},
            {"outsideRenamePress", intent("outsideRenamePress")}, {"outsideRenameAttempt", intent("outsideRenameAttempt")},
            {"newFolderEditing", pane && pane->property("newFolderEditing").toBool()},
            {"renamingEntry", pane && pane->property("renamingEntry").toBool()},
            {"fieldFocus", name && name->hasActiveFocus()},
            {"nativeMenuVisible", editor && editor->property("nativeMenuVisible").toBool()},
            {"paneActive", pane && pane->property("paneActive").toBool()},
            {"contextMenuShowing", pane && pane->property("contextMenuShowing").toBool()}};
    };
    auto fail = [&](const char* reason) {
        qWarning() << "rename-workflow stage" << p.stage << reason << "focus" << window->activeFocusItem();
        qWarning().noquote() << "rename-workflow failure input state" << QJsonDocument(pointerState()).toJson(QJsonDocument::Compact);
        if (!p.pointerEvents.isEmpty())
            qWarning().noquote() << "rename-workflow last pointer event trace" << QJsonDocument(p.pointerEvents.last().toObject()).toJson(QJsonDocument::Compact);
        const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + QStringLiteral(".failure-stage%1.png").arg(p.stage);
        p.stage = -1;
        // POST-VERDICT DIAGNOSTIC ONLY: reading the attached menu can instantiate
        // its deferred QML object. It must never affect the acceptance verdict.
        auto* failedPane = root->findChild<QQuickItem*>("folderView");
        auto* failedField = failedPane ? failedPane->findChild<QQuickItem*>("newFolderName") : nullptr;
        auto* layer = root->findChild<QQuickItem*>("renameOutsideInputLayer");
        auto* handler = root->findChild<QObject*>("renameOutsideTapHandler");
        auto describeObject = [](QObject* node) {
            return QJsonObject{{"present", node != nullptr}, {"objectName", node ? node->objectName() : QString()},
                {"class", node ? QString::fromLatin1(node->metaObject()->className()) : QString()}};
        };
        auto describeFrame = [](QQuickItem* item) {
            const auto rect = item ? item->mapRectToScene(QRectF(0, 0, item->width(), item->height())) : QRectF();
            return QJsonArray{rect.x(), rect.y(), rect.width(), rect.height()};
        };
        const auto fieldCenter = failedField ? failedField->mapToScene(QPointF(failedField->width()/2, failedField->height()/2)) : QPointF();
        QJsonObject layerReceipt{{"handler", describeObject(handler)},
            {"acceptedButtons", handler ? QJsonValue::fromVariant(handler->property("acceptedButtons")) : QJsonValue()},
            {"gesturePolicy", handler ? QJsonValue::fromVariant(handler->property("gesturePolicy")) : QJsonValue()},
            {"handlerEnabled", handler && handler->property("enabled").toBool()},
            {"layer", describeObject(layer)}, {"parent", describeObject(layer ? layer->parentItem() : nullptr)},
            {"frame", describeFrame(layer)}, {"enabled", layer && layer->isEnabled()},
            {"containmentMask", describeObject(layer ? layer->containmentMask() : nullptr)},
            {"fieldCenter", QJsonArray{fieldCenter.x(), fieldCenter.y()}},
            {"containsFieldCenter", layer && failedField && layer->contains(layer->mapFromScene(fieldCenter))}};
        qWarning().noquote() << "POST-VERDICT ONLY rename observer live policy" << QJsonDocument(layerReceipt).toJson(QJsonDocument::Compact);
        if (failedField) {
            for (auto* attached : failedField->findChildren<QObject*>(QString(), Qt::FindDirectChildrenOnly)) {
                if (!attached->inherits("QQuickContextMenu")) continue;
                const auto menuValue = attached->property("menu"); // May instantiate deferred content after verdict.
                auto toObject = [](const QVariant& value) -> QObject* {
                    if (auto* node = value.value<QObject*>()) return node;
                    return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
                };
                auto* menu = toObject(menuValue);
                auto* content = menu ? qobject_cast<QQuickItem*>(toObject(menu->property("contentItem"))) : nullptr;
                QJsonObject menuReceipt{{"attached", describeObject(attached)}, {"menu", describeObject(menu)},
                    {"objectParent", describeObject(menu ? menu->parent() : nullptr)},
                    {"parent", describeObject(menu ? toObject(menu->property("parent")) : nullptr)},
                    {"window", describeObject(menu ? toObject(menu->property("window")) : nullptr)},
                    {"contentItem", describeObject(content)}, {"contentFrame", describeFrame(content)},
                    {"contentWindow", describeObject(content ? content->window() : nullptr)}};
                for (const auto* property : {"visible", "opened", "count", "x", "y", "width", "height", "popupType"})
                    menuReceipt.insert(QString::fromLatin1(property), menu ? QJsonValue::fromVariant(menu->property(property)) : QJsonValue());
                qWarning().noquote() << "POST-VERDICT ONLY rename field attached menu" << QJsonDocument(menuReceipt).toJson(QJsonDocument::Compact);
            }
        }
        p.failureGrab = window->contentItem()->grabToImage();
        if (!p.failureGrab) { QCoreApplication::exit(907); return; }
        connect(p.failureGrab.data(), &QQuickItemGrabResult::ready, this, [path] {
            qWarning() << "rename-workflow failure frame" << path << "saved" << p.failureGrab->saveToFile(path);
            p.failureGrab.clear(); QCoreApplication::exit(907);
        });
        // This only bounds diagnostic capture after a failure; no input/readiness wait changes.
        QTimer::singleShot(1000, this, [] {
            if (p.failureGrab) { qWarning() << "rename-workflow failure frame unavailable before capture deadline"; QCoreApplication::exit(907); }
        });
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline"); return; }
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* owner = view ? object(view->property("activeDirectoryModel")) : nullptr;
    if (!view || !owner) { fail("missing pane/owner"); return; }
    auto* viewport = qobject_cast<QQuickItem*>(object(view->property("renameViewport")));
    auto* field = view->findChild<QQuickItem*>("newFolderName");
    auto* filter = root->findChild<QQuickItem*>("filterNeedle");
    const auto scenario = qEnvironmentVariable("HICS_FM_TEST_RENAME_WORKFLOW_CASE");
    const bool clearRetained = scenario == "focus-conflict-late-retain-clear";
    const bool lateRetain = scenario == "focus-conflict-late-retain" || clearRetained;
    const bool lateInput = scenario == "focus-conflict-late-type" || lateRetain;
    const auto lateText = lateRetain ? QStringLiteral("b") : QStringLiteral("q");
    if (lateInput && (!p.filterPublicationObserved || (p.filterClearInjected && p.clearPublication.isEmpty())) && p.filterPublicationConnected && sender() == owner
        && senderSignalIndex() == owner->metaObject()->indexOfSignal("filterStateChanged()")) {
        QString stateJson;
        if (!QMetaObject::invokeMethod(owner, "filterStateJson", Q_RETURN_ARG(QString, stateJson))) {
            fail("queued filter publication public getter unavailable"); return;
        }
        const auto state = QJsonDocument::fromJson(stateJson.toUtf8()).object();
        if (p.filterClearInjected && state.value("text").toString().isEmpty()) {
            p.clearPublication = QJsonObject{{"state", state}, {"frame", qint64(p.frame)},
                {"senderIsOwner", sender() == owner}, {"signalIndex", senderSignalIndex()}};
            p.barrierStage = -1;
        } else if (!p.filterPublicationObserved && state.value("text").toString() == lateText) {
            p.filterPublicationObserved = true;
            p.filterPublicationFrame = p.frame;
            p.filterPublication = QJsonObject{{"state", state}, {"frame", qint64(p.frame)},
                {"senderIsOwner", sender() == owner}, {"signalIndex", senderSignalIndex()}};
            p.barrierStage = -1;
            if (lateRetain) std::fprintf(stderr, "CONTROLLED FILTER: queued owner filterStateChanged text=b observed before fresh-frame retained-row assertion\n");
        }
    }
    if (lateInput && p.stage == 7 && p.lateTypeFirstError.isEmpty()
        && !owner->property("creatingDirectory").toBool() && !owner->property("creationError").toString().isEmpty()) {
        const auto frozen = QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array();
        p.lateTypeFirstError = QJsonObject{{"frame", qint64(p.frame)},
            {"filterFocus", filter && filter->hasActiveFocus()}, {"filterText", filter ? filter->property("text").toString() : QString()},
            {"fieldFocus", field && field->hasActiveFocus()}, {"fieldText", field ? field->property("text").toString() : QString()},
            {"error", owner->property("creationError").toString()}, {"sourceReceipt", frozen}};
        if (!filter || !filter->hasActiveFocus() || filter->property("text").toString() != lateText
            || !field || field != p.field || field->hasActiveFocus() || owner != p.owner
            || !view->property("newFolderEditing").toBool() || frozen != p.receipt
            || field->property("text").toString() != qEnvironmentVariable("HICS_FM_TEST_RENAME_TYPED")) {
            fail("first observed conflict error stole newer same-focus keyboard intent or discarded frozen draft"); return;
        }
    }
    // Controlled signal-order observation: actual keys at creating=false while
    // the original editor still awaits its authoritative completion/continuation.
    if ((scenario == "repeat-submit-late" || scenario == "cancel-after-worker") && p.stage == 7
        && p.repeatPendingSeen && !p.repeatLateInjected && !p.cancelLateInjected
        && !owner->property("creatingDirectory").toBool()) {
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        if (owner != p.owner || !field || field != p.field || !field->hasActiveFocus()
            || field->property("text").toString() != qEnvironmentVariable("HICS_FM_TEST_RENAME_TYPED")
            || view->property("renameTargetUri").toString() != qEnvironmentVariable("HICS_FM_TEST_RENAME_SOURCE")
            || !editor || !editor->property("continuationPending").toBool()) { fail("late repeat did not observe original pending editor at creating=false"); return; }
        p.lateWindow = QJsonObject{{"creatingDirectory", false}, {"continuationPending", true},
            {"uri", view->property("renameTargetUri").toString()}, {"text", field->property("text").toString()},
            {"originalFieldFocused", field->hasActiveFocus()}, {"sourceReceipt", p.receipt}};
        p.repeatLateInjected = scenario == "repeat-submit-late";
        p.cancelLateInjected = scenario == "cancel-after-worker";
        const QList<Qt::Key> codes = p.cancelLateInjected ? QList<Qt::Key>{Qt::Key_Escape} : QList<Qt::Key>{Qt::Key_Return, Qt::Key_Tab};
        for (const auto code : codes) {
            QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier), release(QEvent::KeyRelease, code, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        }
        std::fprintf(stderr, "CONTROLLED ORDER: real %s at creating=false with original continuationPending editor\n",
            p.cancelLateInjected ? "Escape" : "Enter/Tab");
    }
    auto* crossfade = view->findChild<QObject*>("viewContentCrossfade");
    if (!root->property("fontsReady").toBool() || owner->property("busy").toBool()
        || owner->property("refreshing").toBool() || owner->property("sorting").toBool()
        || view->property("switching").toBool() || (crossfade && crossfade->property("running").toBool())) return;
    const auto mode = qEnvironmentVariable("HICS_FM_TEST_RENAME_VIEW");
    const auto source = qEnvironmentVariable("HICS_FM_TEST_RENAME_SOURCE");
    const auto target = qEnvironmentVariable("HICS_FM_TEST_RENAME_TARGET");
    const auto typed = qEnvironmentVariable("HICS_FM_TEST_RENAME_TYPED");
    const bool enterLatestMenu = scenario == "enter-latest-menu";
    const bool enterLatest = scenario == "enter-latest-pointer" || enterLatestMenu;
    // FilterBar keeps this ordinary control enabled during namespace work.
    // Its popup belongs to the filter, so closing the rename editor cannot
    // legitimately dismiss the user's newer choice menu.
    auto* completionCombo = root->findChild<QQuickItem*>("filterMode");
    auto* completionMenu = completionCombo ? object(completionCombo->property("popup")) : nullptr;
    auto completionOwnsFocus = [&] {
        return enterLatestMenu ? completionMenu && completionMenu->property("visible").toBool()
            && completionCombo && completionCombo->hasActiveFocus() : filter && filter->hasActiveFocus();
    };
    const bool backward = scenario == "previous" || scenario == "first-boundary";
    const bool continuation = scenario == "next" || scenario == "next-chain" || scenario == "repeat-submit"
        || scenario == "repeat-submit-late" || scenario == "previous" || scenario == "same-name" || scenario == "tree-parent-next";
    const bool invalid = scenario == "focus-conflict" || scenario == "focus-invalid" || scenario == "focus-invalid-repeat" || scenario == "tab-invalid-repeat"
        || scenario == "tab-conflict" || scenario == "tab-invalid";
    auto ready = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto frameRect = [](QQuickItem* item) {
        return item ? item->mapRectToScene(QRectF(0, 0, item->width(), item->height())) : QRectF();
    };
    auto visibleRect = [&](QQuickItem* item) {
        auto rect = frameRect(item).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item ? item->parentItem() : nullptr; parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(frameRect(parent));
        return rect;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto focusSnapshot = [&] {
        auto* focus = window->activeFocusItem();
        return QJsonObject{{"objectName", focus ? focus->objectName() : QString()},
            {"class", focus ? QString::fromLatin1(focus->metaObject()->className()) : QString()},
            {"field", field && field->hasActiveFocus()}, {"filter", filter && filter->hasActiveFocus()},
            {"reason", focus ? QJsonValue::fromVariant(focus->property("focusReason")) : QJsonValue()}};
    };
    auto rectJson = [](const QRectF& rect) {
        return QJsonArray{rect.x(), rect.y(), rect.width(), rect.height()};
    };
    auto click = [&](QQuickItem* item, Qt::MouseButton button = Qt::LeftButton, bool drag = false, bool padding = false) {
        if (!item || !item->isVisible() || !item->isEnabled() || visibleRect(item).isEmpty()) return false;
        const auto point = padding ? visibleRect(item).topLeft()+QPointF(1, 1) : visibleRect(item).center();
        QJsonObject eventReceipt{{"stage", p.stage}, {"target", item->objectName()},
            {"class", QString::fromLatin1(item->metaObject()->className())},
            {"frame", rectJson(frameRect(item))}, {"visibleFrame", rectJson(visibleRect(item))},
            {"point", QJsonArray{point.x(), point.y()}}, {"button", int(button)}, {"drag", drag},
            {"focusBefore", focusSnapshot()}, {"sourceReceipt", p.receipt}};
        if (drag) eventReceipt.insert("dragEnd", QJsonArray{point.x(), point.y()+QGuiApplication::styleHints()->startDragDistance()+24});
        bool pressed = false;
        const QList<QEvent::Type> events = drag
            ? QList<QEvent::Type>{QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseMove, QEvent::MouseButtonRelease}
            : QList<QEvent::Type>{QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease};
        QJsonArray eventTrace;
        for (auto type : events) {
            const auto eventPoint = drag && pressed ? point + QPointF(0, QGuiApplication::styleHints()->startDragDistance()+24) : point;
            QMouseEvent event(type, eventPoint, window->mapToGlobal(eventPoint), type == QEvent::MouseMove ? Qt::NoButton : button,
                (type == QEvent::MouseButtonPress || (type == QEvent::MouseMove && pressed)) ? button : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(++p.timestamp);
            QJsonObject trace{{"type", type == QEvent::MouseMove ? "MouseMove" : type == QEvent::MouseButtonPress ? "MouseButtonPress" : "MouseButtonRelease"},
                {"point", QJsonArray{eventPoint.x(), eventPoint.y()}}, {"button", int(event.button())},
                {"buttons", int(event.buttons())}, {"before", pointerState()}};
            QCoreApplication::sendEvent(window, &event);
            trace.insert("after", pointerState());
            eventTrace.append(trace);
            if (type == QEvent::MouseButtonPress) pressed = true;
        }
        eventReceipt.insert("events", eventTrace);
        eventReceipt.insert("focusAfter", focusSnapshot());
        p.pointerEvents.append(eventReceipt);
        return true;
    };
    auto rows = [&] {
        QJsonArray result;
        if (mode == "tree") {
            const auto raw = viewport ? viewport->property("rows") : QVariant();
            const auto values = raw.canConvert<QJSValue>() ? raw.value<QJSValue>().toVariant().toList() : raw.toList();
            for (const auto& value : values) result.append(QJsonObject::fromVariantMap(value.toMap()));
        } else {
            for (int row = 0; row < owner->property("count").toInt(); ++row) {
                QString snapshot;
                QMetaObject::invokeMethod(owner, "rowSourceSnapshot", Q_RETURN_ARG(QString, snapshot), Q_ARG(int, row));
                const auto receipt = QJsonDocument::fromJson(snapshot.toUtf8()).array();
                if (receipt.size() != 1) { fail("row source receipt missing"); return QJsonArray(); }
                result.append(receipt[0]);
            }
        }
        return result;
    };
    auto rowFor = [&](const QString& uri) -> QQuickItem* {
        if (!viewport) return nullptr;
        const auto entries = rows();
        for (int index = 0; index < entries.size(); ++index) {
            if (entries[index].toObject().value("uri").toString() != uri) continue;
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index));
            if (item && item->property("renameAnchorUri").toString() == uri && !visibleRect(item).isEmpty()) return item;
        }
        return nullptr;
    };
    auto selection = [&] {
        QVariant value;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value));
        return QJsonDocument::fromJson(value.toString().toUtf8()).array();
    };
    auto currentUri = [&] {
        auto* projection = mode == "columns" ? view->findChild<QQuickItem*>("columnsView")
            : mode == "gallery" ? view->findChild<QQuickItem*>("galleryView") : mode == "tree" ? viewport : view;
        if (!projection) return QString();
        if (mode == "tree" || mode == "columns" || mode == "gallery") return projection->property("currentUri").toString();
        QString uri;
        QMetaObject::invokeMethod(owner, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, projection->property("currentIndex").toInt()));
        return uri;
    };
    auto sourceClickTarget = [&](QQuickItem* row) -> QQuickItem* {
        return mode == "gallery" ? (row ? qobject_cast<QQuickItem*>(object(row->property("renameNameSlot"))) : nullptr) : row;
    };
    auto diagnoseGallery = [&](const char* phase, QQuickItem* item) {
        if (mode != "gallery") return;
        auto* gallery = view->findChild<QQuickItem*>("galleryView");
        auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
        auto* flick = scroll ? qobject_cast<QQuickItem*>(object(scroll->property("contentItem"))) : nullptr;
        auto* chosenTarget = sourceClickTarget(item);
        const auto point = visibleRect(chosenTarget).center();
        auto* hit = window->contentItem();
        while (auto* child = hit->childAt(hit->mapFromScene(point).x(), hit->mapFromScene(point).y())) hit = child;
        QString hitChain;
        for (auto* node = hit; node; node = node->parentItem())
            hitChain += QStringLiteral("%1(%2) <- ").arg(node->objectName(), QString::fromLatin1(node->metaObject()->className()));
        auto describe = [&](const char* relation, QQuickItem* node, int depth) {
            auto* accessible = QAccessible::queryAccessibleInterface(node);
            qWarning() << "rename-workflow Gallery point candidate" << phase << relation << "depth" << depth
                << "object" << node << "objectName" << node->objectName() << "class" << node->metaObject()->className()
                << "frame" << frameRect(node) << "clippedFrame" << visibleRect(node)
                << "visible" << node->isVisible() << "enabled" << node->isEnabled() << "z" << node->z() << "opacity" << node->opacity()
                << "clip" << node->clip() << "text" << node->property("text") << "symbol" << node->property("symbol")
                << "accessibleName" << (accessible ? accessible->text(QAccessible::Name) : QString())
                << "accessibleRole" << (accessible ? int(accessible->role()) : -1);
        };
        int depth = 0;
        for (auto* node = hit; node; node = node->parentItem()) describe("hit ancestry", node, depth++);
        depth = 0;
        for (auto* node = window->activeFocusItem(); node; node = node->parentItem()) describe("focus ancestry", node, depth++);
        int visited = 0, reported = 0;
        std::function<void(QQuickItem*, int)> visit = [&](QQuickItem* node, int level) {
            if (!node || ++visited > 4000 || level > 30) return;
            if (node->isVisible() && visibleRect(node).contains(point) && reported++ < 128) describe("over click point", node, level);
            for (auto* child : node->childItems()) visit(child, level+1);
        };
        visit(window->contentItem(), 0);
        if (visited > 4000 || reported > 128) qWarning() << "rename-workflow Gallery diagnostic candidate bounds" << visited << reported;
        qWarning() << "rename-workflow Gallery diagnostic" << phase
            << "expectedSource" << source << "selection" << QJsonDocument(selection()).toJson(QJsonDocument::Compact)
            << "currentUri" << currentUri() << "owner" << owner << "savedOwner" << p.owner.data()
            << "galleryOwner" << (gallery ? object(gallery->property("directoryModel")) : nullptr)
            << "publishing" << (gallery ? gallery->property("publishing") : QVariant())
            << "galleryIndex" << (gallery ? gallery->property("currentIndex") : QVariant())
            << "interactionEnabled" << (gallery ? gallery->property("interactionEnabled") : QVariant())
            << "item" << item << "itemUri" << (item ? item->property("renameAnchorUri") : QVariant())
            << "itemIndex" << (item ? item->property("index") : QVariant())
            << "itemSelected" << (item ? item->property("isSelected") : QVariant())
            << "itemFrame" << frameRect(item) << "itemVisible" << visibleRect(item)
            << "chosenClickTarget" << chosenTarget << "chosenClickFrame" << frameRect(chosenTarget)
            << "chosenClickVisible" << visibleRect(chosenTarget) << "clickPoint" << point
            << "viewportFrame" << frameRect(viewport) << "viewportVisible" << visibleRect(viewport)
            << "ribbonMoving" << viewport->property("moving") << "ribbonX" << viewport->property("contentX")
            << "outerMoving" << (flick ? flick->property("moving") : QVariant())
            << "outerY" << (flick ? flick->property("contentY") : QVariant())
            << "focus" << window->activeFocusItem() << "hitChain" << hitChain;
    };
    auto capture = [&](const QString& suffix, int nextStage) {
        p.stage = 90;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix;
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, path, nextStage] {
            const bool saved = m_copyJobGrab->saveToFile(path); m_copyJobGrab.clear();
            if (!saved) { p.stage = -1; QCoreApplication::exit(908); return; }
            p.stage = nextStage;
        });
    };
    if (p.stage == 24) {
        if (p.clearPublication.isEmpty() || p.frame <= quint64(p.clearPublication.value("frame").toInteger())) {
            window->update(); return;
        }
        if (!ready()) return;
        const auto frozen = QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array();
        auto* sourceRow = rowFor(source);
        QQuickItem* indexedRow = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, indexedRow), Q_ARG(int, 1));
        if ((mode != "icons" && mode != "details") || owner != p.owner || rows() != p.before || selection() != p.receipt
            || frozen != p.receipt || currentUri() != source || view->property("currentIndex").toInt() != 1
            || viewport->property("currentIndex").toInt() != 1 || !sourceRow || sourceRow != indexedRow
            || !filter || !filter->hasActiveFocus() || !filter->property("text").toString().isEmpty()
            || !field || field != p.field || field->hasActiveFocus() || field->property("text").toString() != typed
            || !view->property("newFolderEditing").toBool() || view->property("renameTargetUri").toString() != source
            || owner->property("creationError").toString() != p.lateTypeFirstError.value("error").toString()) {
            fail("real filter Escape must restore exact full projection and source cursor without cancelling conflict draft"); return;
        }
        p.clearedVisibleRow = QJsonObject{{"index", 1}, {"uri", sourceRow->property("renameAnchorUri").toString()},
            {"frame", rectJson(frameRect(sourceRow))}, {"visibleFrame", rectJson(visibleRect(sourceRow))},
            {"sourceReceipt", selection()}, {"frameNumber", qint64(p.frame)}};
        capture(".result.png", 8); return;
    }
    auto galleryWheel = [&](int angle) {
        auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
        const auto outer = visibleRect(scroll);
        if (outer.isEmpty()) return false;
        // Left background avoids the source action block and byte-name hint.
        const auto point = QPointF(outer.left() + 4, outer.top() + 16);
        auto* flick = scroll ? qobject_cast<QQuickItem*>(object(scroll->property("contentItem"))) : nullptr;
        const auto beforeY = flick ? flick->property("contentY") : QVariant();
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        const auto global = window->mapToGlobal(point);
        QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &hover);
        QWheelEvent wheel(point, global, QPoint(), QPoint(0, angle), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
        wheel.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &wheel);
        QString chain;
        QQuickItem* hit = window->contentItem();
        for (int depth = 0; hit && depth < 32; ++depth) {
            chain += QStringLiteral("%1(%2) -> ").arg(hit->objectName(), QString::fromLatin1(hit->metaObject()->className()));
            auto* next = hit->childAt(hit->mapFromScene(point).x(), hit->mapFromScene(point).y());
            if (!next) break;
            hit = next;
        }
        qWarning() << "rename-workflow Gallery wheel dispatch" << "stage" << p.stage << "attempt" << p.galleryScrollWheels
            << "angle" << angle << "point" << point << "outer" << outer << "accepted" << wheel.isAccepted()
            << "beforeY" << beforeY << "afterY" << (flick ? flick->property("contentY") : QVariant())
            << "anchored" << (editor ? editor->property("anchoredPlacement") : QVariant())
            << "enabled" << (flick && flick->isEnabled()) << "interactive" << (flick ? flick->property("interactive") : QVariant())
            << "hitChain" << chain;
        p.barrierStage = -1;
        return true;
    };
    if (p.stage == 30 || p.stage == 32) {
        if (!ready()) return;
        auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
        auto* flick = scroll ? qobject_cast<QQuickItem*>(object(scroll->property("contentItem"))) : nullptr;
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        if (!flick || !editor) { fail("gallery scroll editor unavailable"); return; }
        if (flick->property("moving").toBool()) { p.barrierStage = -1; return; }
        qWarning() << "rename-workflow Gallery wheel settled" << "stage" << p.stage << "attempt" << p.galleryScrollWheels
            << "outerY" << flick->property("contentY") << "anchored" << editor->property("anchoredPlacement")
            << "contentHeight" << flick->property("contentHeight") << "height" << flick->height();
        const bool returning = p.stage == 32;
        const bool anchored = editor->property("anchoredPlacement").toBool();
        if (anchored != returning) {
            if (++p.galleryScrollWheels > 16 || !galleryWheel(returning ? -12000 : 12000)) {
                fail("real Gallery wheel failed to reach requested inline/fallback geometry"); return;
            }
            return;
        }
        if (field != p.field || owner != p.owner || !field->hasActiveFocus()
            || field->property("text").toString() != typed || selection() != p.receipt
            || !view->property("newFolderEditing").toBool() || view->property("renameTargetUri").toString() != source
            || owner->property("creatingDirectory").toBool() || !owner->property("creationError").toString().isEmpty()) {
            fail("Gallery wheel discarded frozen editor/draft/identity or started mutation"); return;
        }
        auto* actions = view->findChild<QQuickItem*>("renameActionSurface");
        p.galleryScrollStates.append(QJsonObject{{"anchored", anchored}, {"field", rectJson(frameRect(field))},
            {"actions", rectJson(frameRect(actions))}, {"gallery", rectJson(visibleRect(view->findChild<QQuickItem*>("galleryView")))},
            {"filter", rectJson(frameRect(filter))}, {"contentY", flick->property("contentY").toDouble()},
            {"frame", qint64(p.frame)}, {"text", field->property("text").toString()},
            {"uri", view->property("renameTargetUri").toString()}, {"receipt", selection()}});
        if (!returning) { capture(".scrolled.png", 31); return; }
        if (!click(field)) { fail("returned Gallery field not clickable"); return; }
        p.stage = 7; return;
    }
    if (p.stage == 31) {
        if (!ready()) return;
        p.stage = 32; p.galleryScrollWheels = 0;
        if (!galleryWheel(-12000)) { fail("Gallery return wheel unavailable"); return; }
        return;
    }
    if (p.stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../rename-workflow-fixture")) { fail("not owned fixture"); return; }
        if (!ready()) return;
        // Actual toolbar click exposes a normal enabled focus target before editing.
        if (!click(root->findChild<QQuickItem*>("filterButton"))) { fail("filter toolbar unavailable"); return; }
        p.stage = 1; return;
    }
    if (p.stage == 1) {
        if (!ready() || !filter || !filter->isVisible()) return;
        auto* initial = view->findChild<QObject*>("listViewport");
        QQuickItem* item = nullptr;
        if (!initial || !QMetaObject::invokeMethod(initial, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, 0)) || !click(item)) { fail("initial row unavailable"); return; }
        key(mode == "icons" ? Qt::Key_1 : mode == "details" ? Qt::Key_2 : mode == "columns" ? Qt::Key_3 : mode == "tree" ? Qt::Key_4 : Qt::Key_5, Qt::ControlModifier);
        p.stage = 2; return;
    }
    if (!viewport || viewport->property("moving").toBool()) return;
    if (p.stage == 2) {
        if (!ready()) return;
        if (mode == "gallery") {
            auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
            auto* flick = scroll ? qobject_cast<QQuickItem*>(object(scroll->property("contentItem"))) : nullptr;
            if (!flick) { fail("Gallery outer scroll viewport missing"); return; }
            if (flick->property("moving").toBool()) { p.barrierStage = -1; return; }
        }
        if (mode == "gallery" && visibleRect(viewport).height()+1 < viewport->height()) {
            auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
            auto* flick = scroll ? qobject_cast<QQuickItem*>(object(scroll->property("contentItem"))) : nullptr;
            if (!flick || flick->property("moving").toBool()) return;
            if (++p.revealWheels > 8) { fail("Gallery ribbon not revealed by real outer wheel"); return; }
            const auto outer = visibleRect(scroll);
            if (outer.isEmpty()) { fail("Gallery outer scroll frame missing"); return; }
            const auto point = QPointF(outer.center().x(), outer.top()+16);
            const auto global = window->mapToGlobal(point);
            QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            hover.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &hover);
            QWheelEvent wheel(point, global, QPoint(), QPoint(0, -12000), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            wheel.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &wheel);
            p.barrierStage = -1; return;
        }
        if (scenario == "last-boundary") {
            const auto entries = rows();
            if (entries.isEmpty() || entries.last().toObject().value("uri").toString() != source) {
                fail("last-boundary source is not the exact last projection URI"); return;
            }
            if (!p.sourceEndSent) {
                // Wait for the normal projection-switch focus handoff; End must
                // traverse the real key route, never the toolbar/filter editor.
                auto* focus = window->activeFocusItem();
                while (focus && focus != view) focus = focus->parentItem();
                if (!window->isActive() || focus != view) { p.barrierStage = -1; return; }
                key(Qt::Key_End);
                p.sourceEndSent = true;
                p.barrierStage = -1;
                return;
            }
            // ready() and moving=false above require a fresh settled frame after
            // End. Keep the ordinary source click/F2 and all rename oracles.
            if (currentUri() != source) { fail("real End did not select the exact last source URI"); return; }
        }
        auto* item = rowFor(source);
        if (p.sourceRevealIndex >= 0 || !item) {
            const auto entries = rows();
            QJsonArray uris;
            for (const auto& entry : entries) uris.append(entry.toObject().value("uri"));
            if (p.sourceRevealIndex < 0) {
                if (scenario == "last-boundary") { fail("End source has no actual visible delegate"); return; }
                bool containsSource = false;
                for (const auto& entry : entries)
                    containsSource |= entry.toObject().value("uri").toString() == source;
                if (!containsSource) { fail("reveal source missing from projection"); return; }
                auto* focus = window->activeFocusItem();
                while (focus && focus != view) focus = focus->parentItem();
                if (!window->isActive() || focus != view) { p.barrierStage = -1; return; }
                p.sourceRevealRows = uris;
                p.sourceRevealIndex = 0;
                key(Qt::Key_Home);
                p.barrierStage = -1;
                return;
            }
            // Observe every real navigation step after a fresh settled frame.
            // Refuse changed topology or a lost key route rather than guessing.
            if (uris != p.sourceRevealRows || p.sourceRevealIndex >= uris.size()
                || currentUri() != uris[p.sourceRevealIndex].toString()) {
                fail("source reveal changed topology or lost the real key route"); return;
            }
            if (currentUri() != source) {
                if (++p.sourceRevealIndex >= entries.size()) { fail("source reveal exceeded projection row count"); return; }
                key(mode == "icons" || mode == "gallery" ? Qt::Key_Right : Qt::Key_Down);
                p.barrierStage = -1;
                return;
            }
            if (!item) { fail("keyboard-revealed source has no actual visible delegate"); return; }
        }
        if (scenario == "tree-parent-next") {
            const auto raw = item->property("modelData");
            const auto metadata = raw.canConvert<QJSValue>() ? raw.value<QJSValue>().toVariant().toMap() : raw.toMap();
            if (metadata.value("loading").toBool()) return;
            if (!metadata.value("expanded").toBool()) {
                const auto name = QStringLiteral("treeTwisty-%1").arg(item->property("index").toInt());
                if (!click(item->findChild<QQuickItem*>(name))) { fail("parent actual twisty unavailable"); return; }
                p.barrierStage = -1; return;
            }
            const auto childUri = source + "/a-child.txt";
            auto* child = rowFor(childUri);
            if (!child) return;
            const auto entries = rows();
            for (const auto& entry : entries)
                if (entry.toObject().value("loading").toBool()) return;
            const auto childValue = child->property("modelData");
            const auto childData = childValue.canConvert<QJSValue>() ? childValue.value<QJSValue>().toVariant().toMap() : childValue.toMap();
            const auto childReceipt = QJsonDocument::fromJson(childData.value("sourceSnapshot").toString().toUtf8()).array();
            if (childData.value("uri").toString() != childUri || childReceipt.size() != 1
                || childReceipt[0].toObject().value("uri").toString() != childUri
                || !childReceipt[0].toObject().value("identity").isObject()) return;
        }
        p.before = rows();
        for (int index = 0; index < p.before.size(); ++index) {
            if (p.before[index].toObject().value("uri").toString() != source) continue;
            const int adjacent = index + (backward ? -1 : 1);
            p.neighbor = adjacent >= 0 && adjacent < p.before.size() ? p.before[adjacent].toObject().value("uri").toString() : QString();
            if (continuation && adjacent >= 0 && adjacent < p.before.size()) {
                p.neighborReceipt = p.before[adjacent].toObject();
                if (mode == "tree") {
                    const auto receipt = QJsonDocument::fromJson(p.neighborReceipt.value("sourceSnapshot").toString().toUtf8()).array();
                    if (receipt.size() != 1) return;
                    p.neighborReceipt = receipt[0].toObject();
                }
                if (p.neighborReceipt.value("uri").toString() != p.neighbor
                    || !p.neighborReceipt.value("identity").isObject()) { fail("neighbor lacks frozen URI/identity receipt"); return; }
            }
        }
        if (scenario == "tree-parent-next" && p.neighbor != source + "/a-child.txt") { fail("expanded parent next must freeze its actual visible child"); return; }
        auto* chosenTarget = sourceClickTarget(item);
        if (mode == "gallery") {
            if (!chosenTarget || !chosenTarget->isVisible() || !chosenTarget->isEnabled() || visibleRect(chosenTarget).isEmpty()) { fail("Gallery source live caption is not a reachable click target"); return; }
            const auto point = visibleRect(chosenTarget).center();
            bool coveredByButton = false;
            std::function<void(QQuickItem*)> checkButton = [&](QQuickItem* node) {
                if (qobject_cast<QQuickAbstractButton*>(node) && node->isVisible() && node->isEnabled() && visibleRect(node).contains(point)) {
                    coveredByButton = true;
                    qWarning() << "rename-workflow source caption covered by enabled descendant button" << node << node->property("text") << frameRect(node) << point;
                }
                for (auto* child : node->childItems()) checkButton(child);
            };
            checkButton(item);
            if (coveredByButton) { fail("Gallery source caption point overlaps an enabled descendant button"); return; }
        }
        diagnoseGallery("before source click", item);
        if (!click(chosenTarget)) { fail("source pointer click unavailable"); return; }
        diagnoseGallery("after source click", item);
        p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!ready()) return;
        p.receipt = selection(); p.owner = owner;
        if (p.receipt.size() != 1 || p.receipt[0].toObject().value("uri").toString() != source
            || !p.receipt[0].toObject().value("identity").isObject() || currentUri() != source) {
            diagnoseGallery("stage3 mismatch", rowFor(source));
            fail("source selection/current receipt mismatch"); return;
        }
        if (mode == "gallery") {
            auto* sourceCard = rowFor(source);
            auto* sourceName = sourceCard ? qobject_cast<QQuickItem*>(object(sourceCard->property("renameNameSlot"))) : nullptr;
            p.galleryOriginalNameRect = frameRect(sourceName);
        }
        key(Qt::Key_F2);
        if (scenario == "rapid-input") {
            // Intentionally no frame, timer, focus check or callback between F2 and typing.
            p.field = view->findChild<QQuickItem*>("newFolderName");
            key(Qt::Key_A, Qt::ControlModifier);
            for (const auto ch : typed) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
            p.rapidInputSameDispatch = true;
            std::fprintf(stderr, "CONTROLLED ORDER: real F2/CtrlA/ASCII text in one dispatch with no focus wait\n");
            p.stage = 5; return;
        }
        p.stage = 4; return;
    }
    if (p.stage == 4) {
        if (!ready() || !field || !field->hasActiveFocus()) return;
        if (!view->property("newFolderEditing").toBool() || view->property("renameTargetUri").toString() != source
            || object(view->property("entryEditOwner")) != p.owner) { fail("F2 editor not bound to frozen source"); return; }
        p.field = field;
        key(Qt::Key_A, Qt::ControlModifier);
        for (const auto ch : typed) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
        p.stage = 5; return;
    }
    if (p.stage == 5) {
        if (!ready()) return;
        if (scenario == "rapid-input" && (!field || !field->hasActiveFocus()
            || field->property("text").toString() != typed || !view->property("newFolderEditing").toBool()
            || view->property("renameTargetUri").toString() != source || object(view->property("entryEditOwner")) != p.owner)) {
            qWarning() << "rename-workflow rapid input" << "expectedText" << typed << "actualText" << (field ? field->property("text") : QVariant())
                << "fieldFocus" << (field && field->hasActiveFocus()) << "activeFocus" << window->activeFocusItem()
                << "expectedUri" << source << "editorUri" << view->property("renameTargetUri");
            fail("immediate input after F2 must reach the active frozen-source field"); return;
        }
        if (field != p.field || field->property("text").toString() != typed || visibleRect(field).isEmpty()) { fail("real text input/frame mismatch"); return; }
        if (mode == "gallery" && (scenario == "focus-inside" || scenario == "focus-own-cancel" || scenario == "gallery-scroll")) {
            auto* gallery = view->findChild<QQuickItem*>("galleryView");
            auto* actions = view->findChild<QQuickItem*>("renameActionSurface");
            auto* slot = view->findChild<QQuickItem*>("galleryRenameActionSlot");
            auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
            const auto reserved = editor ? editor->property("reservedActionRect").toRectF() : QRectF();
            const auto effective = view->mapRectToScene(reserved);
            auto* sourceCard = rowFor(source);
            auto hidden = [&](const char* name) {
                auto* item = sourceCard ? sourceCard->findChild<QQuickItem*>(name) : nullptr;
                return item && (!item->isVisible() || item->opacity() == 0);
            };
            const bool ownVisualsHidden = hidden("galleryRibbonIcon") && hidden("galleryRibbonThumbnail") && hidden("cutVisualName");
            QJsonArray obstacles;
            // Actual visible scene rectangles, independent of editor placement properties.
            QList<QQuickItem*> pending{gallery};
            while (!pending.isEmpty()) {
                auto* item = pending.takeLast();
                if (!item) continue;
                pending.append(item->childItems());
                const auto name = item->objectName();
                const bool card = item->property("renameAnchorUri").isValid();
                const bool label = name == "cutVisualName" && item->opacity() > 0;
                const bool toolbar = qobject_cast<QQuickAbstractButton*>(item) != nullptr;
                if ((card || label || toolbar) && item->isVisible() && !visibleRect(item).isEmpty())
                    obstacles.append(QJsonObject{{"kind", card ? "card" : label ? "name" : "toolbar"},
                        {"objectName", name}, {"sourceCard", card && item->property("renameAnchorUri").toString() == source},
                        {"rect", rectJson(visibleRect(item))}});
            }
            p.galleryRenameGeometry = QJsonObject{{"field", rectJson(frameRect(field))},
                {"actions", rectJson(frameRect(actions))}, {"actionsVisible", actions && actions->isVisible()},
                {"gallery", rectJson(visibleRect(gallery))}, {"slotPresent", slot != nullptr},
                {"scrollClip", rectJson(visibleRect(view->findChild<QQuickItem*>("galleryScroll")))},
                {"sourceCard", rectJson(visibleRect(sourceCard))},
                {"effective", rectJson(effective)}, {"anchored", editor && editor->property("anchoredPlacement").toBool()},
                {"ownVisualsHidden", ownVisualsHidden}, {"originalName", rectJson(p.galleryOriginalNameRect)},
                {"slot", rectJson(visibleRect(slot))}, {"obstacles", obstacles}, {"frame", qint64(p.frame)}};
        }
        p.preArmSnapshot = QJsonObject{{"text", field->property("text").toString()},
            {"cursor", field->property("cursorPosition").toInt()}, {"selectionStart", field->property("selectionStart").toInt()},
            {"selectionEnd", field->property("selectionEnd").toInt()}, {"uri", view->property("renameTargetUri").toString()},
            {"receipt", selection()}};
        capture(".editor.png", 6); return;
    }
    if (p.stage == 6) {
        if (!ready()) return;
        p.stage = 7;
        if (scenario == "gallery-scroll") {
            p.stage = 30;
            if (!galleryWheel(12000)) { fail("Gallery scroll wheel unavailable"); return; }
        } else if (scenario == "focus-keyboard-select-all-after-undo") {
            // Controlled clipboard seed; Ctrl+C must copy through the actual
            // TextInput key path, without any field/private method invocation.
            hics::FilenameClipboardReader::publishText(QStringLiteral("rename-keyboard-seed"));
            key(Qt::Key_A, Qt::ControlModifier);
            key(Qt::Key_Delete);
            const auto textAfterDelete = field->property("text").toString();
            key(Qt::Key_Z, Qt::ControlModifier);
            for (const auto* property : {"text", "selectedText", "cursorPosition", "selectionStart", "selectionEnd", "canUndo", "canRedo"})
                p.keyboardAfterUndo.insert(QString::fromLatin1(property), QJsonValue::fromVariant(field->property(property)));
            p.keyboardAfterUndo.insert("sourceReceipt", selection());
            p.keyboardAfterUndo.insert("textAfterDelete", textAfterDelete);
            key(Qt::Key_A, Qt::ControlModifier);
            key(Qt::Key_C, Qt::ControlModifier);
            p.keyboardSelectionSameDispatch = true;
            std::fprintf(stderr, "CONTROLLED KEYS: real CtrlA Delete CtrlZ CtrlA CtrlC in same dispatch after rename input; no selection method invokes\n");
        } else if (scenario == "focus-menu-actions") {
            // Controlled fixture clipboard setup; all subsequent clipboard changes
            // must come from real menu commands on this frozen editor.
            hics::FilenameClipboardReader::publishText(QStringLiteral("rename-menu-seed"));
            p.stage = 17;
        } else if (scenario == "focus-drag") {
            if (!click(filter, Qt::LeftButton, true)) { fail("outside drag target unavailable"); return; }
        } else if (scenario == "focus-support") {
            if (!click(view->findChild<QQuickItem*>("renameSupportScroll"), Qt::LeftButton, false, true)) { fail("actual visible support padding unavailable"); return; }
        } else if (scenario == "focus-own-cancel") {
            if (!click(view->findChild<QQuickItem*>("createFolderCancel"))) { fail("own cancel button unavailable"); return; }
        } else if (scenario == "focus-inside" || scenario == "focus-context-menu") {
            if (scenario == "focus-context-menu" && qEnvironmentVariableIntValue("HICS_FM_TEST_DISABLE_RENAME_OBSERVER") == 1) {
                auto* diagnosticLayer = root->findChild<QQuickItem*>("renameOutsideInputLayer");
                if (!diagnosticLayer) { fail("diagnostic observer layer not found"); return; }
                diagnosticLayer->setEnabled(false);
                std::fprintf(stderr, "CONTROLLED DIAGNOSTIC ONLY: rename observer layer disabled before actual right click; not acceptance evidence\n");
            }
            if (!click(field, scenario == "focus-context-menu" ? Qt::RightButton : Qt::LeftButton)) { fail("actual editor pointer target unavailable"); return; }
            if (scenario == "focus-context-menu") p.stage = 15;
        } else if (scenario == "cancel") key(Qt::Key_Escape);
        else if (enterLatest) {
            key(Qt::Key_Return);
            if (!owner->property("creatingDirectory").toBool()) { fail("Enter must admit worker before newer pointer intent"); return; }
            auto* targetControl = enterLatestMenu ? completionCombo : filter;
            if (!click(targetControl)) { fail("Enter newer actual pointer target unavailable"); return; }
            if (!completionOwnsFocus()) { fail("Enter newer filter control focus/open popup unavailable"); return; }
            const int menuHighlightBefore = completionCombo ? completionCombo->property("highlightedIndex").toInt() : -1;
            if (enterLatestMenu) {
                // Basic ComboBox intentionally keeps keyboard focus on the
                // control while its non-focusing popup displays choices.
                key(Qt::Key_Down);
                if (!completionOwnsFocus() || completionCombo->property("highlightedIndex").toInt() != menuHighlightBefore + 1
                    || !owner->property("creatingDirectory").toBool()) {
                    fail("real Down did not route through focused ComboBox to its open pending-operation choices"); return;
                }
            }
            p.completionAdmission = QJsonObject{{"creatingDirectory", true}, {"filterFocus", filter->hasActiveFocus()}, {"menuVisible", completionMenu && completionMenu->property("visible").toBool()},
                {"comboFocus", completionCombo && completionCombo->hasActiveFocus()},
                {"menuHighlightBefore", menuHighlightBefore},
                {"menuHighlightAfter", completionCombo ? completionCombo->property("highlightedIndex").toInt() : -1},
                {"sourceReceipt", p.receipt}, {"editorSourceReceipt", QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array()},
                {"uri", view->property("renameTargetUri").toString()}, {"inputRevision", view->property("externalInputRevision").toDouble()}};
            std::fprintf(stderr, "CONTROLLED ORDER: real Enter admitted creating=true then actual %s click in same dispatch\n", enterLatestMenu ? "filter mode menu with real Down" : "filter");
        }
        else if (scenario == "rapid-input") key(Qt::Key_Return);
        else if (scenario.startsWith("focus-")) {
            if (lateInput && !p.filterPublicationConnected) {
                if (owner->metaObject()->indexOfSignal("filterStateChanged()") < 0
                    || !connect(owner, SIGNAL(filterStateChanged()), this, SLOT(check()), Qt::QueuedConnection)) {
                    fail("queued terminal filter publication observation unavailable"); return;
                }
                p.filterPublicationConnected = true;
            }
            if (!click(filter)) { fail("actual outside filter click unavailable"); return; }
            if (lateInput) {
                p.lateTypeAdmission = QJsonObject{{"creatingDirectory", owner->property("creatingDirectory").toBool()},
                    {"filterFocus", filter && filter->hasActiveFocus()}, {"sourceReceipt", p.receipt}};
                if (!owner->property("creatingDirectory").toBool() || !filter || !filter->hasActiveFocus()) {
                    qWarning() << "rename-workflow late-type exact admission" << p.lateTypeAdmission;
                    fail("same-stack late type requires admitted worker and actual filter focus before text"); return;
                }
                key(lateRetain ? Qt::Key_B : Qt::Key_Q, Qt::NoModifier, lateText);
                p.lateTypeAdmission.insert("filterTextAfterKey", filter->property("text").toString());
                if (!filter->hasActiveFocus() || filter->property("text").toString() != lateText) { fail("same-stack late text failed to reach clicked filter"); return; }
                std::fprintf(stderr, "CONTROLLED ORDER: rename outside conflict admitted creating=true then real filter %s in same dispatch\n", qPrintable(lateText));
            }
        } else if (scenario == "programmatic-focus") {
            // Deliberate negative control, explicitly not user focus-loss evidence.
            filter->forceActiveFocus(Qt::OtherFocusReason);
        } else {
            if ((scenario == "repeat-submit-late" || scenario == "cancel-after-worker") && !p.repeatConnected) {
                if (owner->metaObject()->indexOfSignal("creatingDirectoryChanged()") < 0
                    || !connect(owner, SIGNAL(creatingDirectoryChanged()), this, SLOT(check()), Qt::DirectConnection)) { fail("late repeat signal observation unavailable"); return; }
                p.repeatConnected = true;
            }
            key(backward ? Qt::Key_Backtab : Qt::Key_Tab, backward ? Qt::ShiftModifier : Qt::NoModifier);
            if (scenario == "repeat-submit" || scenario == "repeat-submit-late" || scenario == "cancel-after-worker") {
                p.repeatPendingSeen = owner->property("creatingDirectory").toBool();
                if (!p.repeatPendingSeen) { fail("repeat-submit did not observe admitted pending mutation"); return; }
                if (scenario != "cancel-after-worker") { key(Qt::Key_Return); key(Qt::Key_Tab); }
            }
            if (scenario == "latest-pointer" && !click(filter)) { fail("newer actual pointer intent unavailable"); return; }
        }
        return;
    }
    if (p.stage == 7) {
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        if (p.invalidRepeatInjected) {
            if (!ready()) return;
            if (!field || field->property("readOnly").toBool() || (editor && editor->property("continuationPending").toBool())) {
                fail("second identical invalid submission left editor read-only or continuation pending at next fresh frame"); return;
            }
        }
        if (editor && editor->property("continuationPending").toBool()) { p.barrierStage = -1; return; }
        if (enterLatest && !owner->property("creatingDirectory").toBool() && !p.completionFrameArmed) {
            p.completionFrameArmed = true;
            p.completionBarrier = p.frame;
            window->update(); return;
        }
        if (!ready() || owner->property("creatingDirectory").toBool()
            || (enterLatest && p.frame <= p.completionBarrier)) return;
        if (enterLatest && p.firstCompletionFrame.isEmpty()) {
            p.firstCompletionFrame = QJsonObject{{"frame", qint64(p.frame)}, {"filterFocus", filter && filter->hasActiveFocus()},
                {"newOwnerFocus", completionOwnsFocus()}, {"completionBarrier", qint64(p.completionBarrier)},
                {"menuOpened", completionMenu && completionMenu->property("opened").toBool()},
                {"menuVisible", completionMenu && completionMenu->property("visible").toBool()},
                {"menuFocus", completionMenu && completionMenu->property("activeFocus").toBool()},
                {"comboFocus", completionCombo && completionCombo->hasActiveFocus()},
                {"editorOpen", view->property("newFolderEditing").toBool()}, {"ownerUnchanged", owner == p.owner},
                {"inputRevision", view->property("externalInputRevision").toDouble()}};
            if (!completionOwnsFocus()) { fail("Enter completion first fresh frame stole newer input focus"); return; }
        }
        if (owner != p.owner) { fail("operation changed pane owner"); return; }
        if (lateInput) {
            if (!p.filterPublicationObserved || p.frame <= p.filterPublicationFrame) {
                window->update(); return;
            }
            const auto visible = rows();
            const auto selected = selection();
            const auto frozen = QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array();
            if (p.lateTypeFirstError.isEmpty() || owner->property("creationError").toString().isEmpty()
                || !filter || !filter->hasActiveFocus() || filter->property("text").toString() != lateText
                || !field || field != p.field || field->hasActiveFocus() || field->property("text").toString() != typed
                || !view->property("newFolderEditing").toBool() || view->property("renameTargetUri").toString() != source
                || frozen != p.receipt || (!lateRetain && (!visible.isEmpty() || !selected.isEmpty() || !currentUri().isEmpty()))) {
                qWarning() << "rename-filter result" << mode << visible.size() << selected.size()
                    << currentUri() << "source retained" << (frozen == p.receipt);
                fail("late keyboard intent conflict lost filter focus, frozen editor receipt, or exact filtered selection"); return;
            }
            if (lateRetain) {
                const auto retainedRows = mode == "tree" && visible.size() == 1
                    ? QJsonDocument::fromJson(visible[0].toObject().value("sourceSnapshot").toString().toUtf8()).array() : visible;
                QQuickItem* rowZero = nullptr;
                QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, rowZero), Q_ARG(int, 0));
                auto* gallery = view->findChild<QQuickItem*>("galleryView");
                if (retainedRows != p.receipt || selected != p.receipt || currentUri() != source
                    || !rowZero || rowZero->property("renameAnchorUri").toString() != source || visibleRect(rowZero).isEmpty()
                    || rowFor(source) != rowZero || (mode == "gallery" && (!gallery || gallery->property("currentIndex").toInt() != 0))) {
                    auto describeRow = [&](QQuickItem* item) {
                        return QJsonObject{{"address", QString::number(quintptr(item), 16)}, {"present", item != nullptr},
                            {"uri", item ? item->property("renameAnchorUri").toString() : QString()},
                            {"frame", item ? rectJson(frameRect(item)) : QJsonArray()},
                            {"visibleFrame", item ? rectJson(visibleRect(item)) : QJsonArray()}};
                    };
                    auto* sourceRow = rowFor(source);
                    const QJsonObject retainedFailure{{"mode", mode}, {"source", source}, {"expectedReceipt", p.receipt},
                        {"visible", visible}, {"retainedRows", retainedRows}, {"selected", selected}, {"frozenReceipt", frozen},
                        {"currentUri", currentUri()}, {"rootCurrentIndex", view->property("currentIndex").toInt()},
                        {"viewportCurrentIndex", viewport->property("currentIndex").toInt()},
                        {"galleryCurrentIndex", gallery ? gallery->property("currentIndex").toInt() : -1},
                        {"rowZero", describeRow(rowZero)}, {"rowForSource", describeRow(sourceRow)},
                        {"rowForSourceIsRowZero", sourceRow == rowZero}};
                    std::fprintf(stderr, "rename-workflow retained-filter failure values %s\n",
                        QJsonDocument(retainedFailure).toJson(QJsonDocument::Compact).constData());
                    fail("terminal retained filter must publish exact source receipt, visible row zero and current index zero"); return;
                }
                p.retainedVisibleRow = QJsonObject{{"index", 0}, {"uri", rowZero->property("renameAnchorUri").toString()},
                    {"frame", rectJson(frameRect(rowZero))}, {"visibleFrame", rectJson(visibleRect(rowZero))},
                    {"sourceReceipt", retainedRows}, {"frameNumber", qint64(p.frame)}};
                if (clearRetained) {
                    p.filterClearInjected = true;
                    p.stage = 24;
                    std::fprintf(stderr, "CONTROLLED FILTER CLEAR: one real Escape on focused nonempty filter after exact retained-row fresh frame\n");
                    key(Qt::Key_Escape);
                    return;
                }
            }
            capture(".result.png", 8); return;
        }
        if (invalid || scenario == "gallery-scroll" || scenario == "programmatic-focus" || scenario == "focus-inside" || scenario == "focus-context-menu" || scenario == "focus-drag" || scenario == "focus-support" || scenario == "focus-menu-actions" || scenario == "focus-keyboard-select-all-after-undo") {
            if (!view->property("newFolderEditing").toBool() || field != p.field
                || field->property("text").toString() != typed || view->property("renameTargetUri").toString() != source
                || currentUri() != source || selection() != p.receipt) { fail("failed/excluded input discarded frozen draft/current/selection"); return; }
            if ((scenario == "focus-inside" || scenario == "focus-context-menu" || scenario == "focus-menu-actions" || scenario == "focus-keyboard-select-all-after-undo")
                && (!field->hasActiveFocus() || !owner->property("creationError").toString().isEmpty())) { fail("editor interaction committed/refocused away from intact draft"); return; }
            if (invalid && (owner->property("creationError").toString().isEmpty() || !field->hasActiveFocus())) { fail("invalid outside click must retain inline error and refocus editor"); return; }
            if (scenario == "programmatic-focus" && (!filter->hasActiveFocus() || !owner->property("creationError").toString().isEmpty())) { fail("programmatic focus incorrectly committed/refocused"); return; }
            if (scenario == "focus-keyboard-select-all-after-undo") {
                if (!p.keyboardSelectionSameDispatch || field->property("selectionStart").toInt() != 0
                    || field->property("selectionEnd").toInt() != typed.size() || QGuiApplication::clipboard()->text() != typed
                    || !p.keyboardAfterUndo.value("textAfterDelete").toString().isEmpty()
                    || p.keyboardAfterUndo.value("text").toString() != typed
                    || p.keyboardAfterUndo.value("sourceReceipt").toArray() != p.receipt || !rowFor(source)
                    || QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array() != p.receipt) {
                    fail("actual keyboard SelectAll after Delete Undo must restore full valid range and copy exact frozen draft"); return;
                }
            }
            if (scenario == "focus-invalid-repeat" || scenario == "tab-invalid-repeat") {
                if (!field->hasActiveFocus() || field->property("readOnly").toBool()
                    || field->property("cursorPosition").toInt() != p.preArmSnapshot.value("cursor").toInt()
                    || field->property("selectionStart").toInt() != p.preArmSnapshot.value("selectionStart").toInt()
                    || field->property("selectionEnd").toInt() != p.preArmSnapshot.value("selectionEnd").toInt()) {
                    fail("identical invalid submission lost exact first-error draft selection or writable focus"); return;
                }
                if (!p.invalidRepeatInjected) {
                    p.invalidRepeatFirst = QJsonObject{{"text", field->property("text").toString()},
                        {"cursor", field->property("cursorPosition").toInt()}, {"selectionStart", field->property("selectionStart").toInt()},
                        {"selectionEnd", field->property("selectionEnd").toInt()}, {"fieldFocus", field->hasActiveFocus()},
                        {"readOnly", field->property("readOnly").toBool()}, {"sourceReceipt", selection()},
                        {"uri", view->property("renameTargetUri").toString()}, {"error", owner->property("creationError").toString()}};
                    capture(".repeat-first-error.png", 20); return;
                }
                if (owner->property("creationError").toString() != p.invalidRepeatFirst.value("error").toString()) {
                    fail("second unchanged invalid draft changed exact validation error"); return;
                }
            }
            capture(".result.png", 8); return;
        }
        const auto expectedNeighbor = scenario == "tree-parent-next" ? target + p.neighbor.mid(source.size()) : p.neighbor;
        const auto expected = continuation ? expectedNeighbor : (scenario == "cancel" || scenario == "focus-own-cancel") ? source : target;
        const auto selected = selection();
        if (continuation) {
            if (p.neighbor.isEmpty() || !view->property("newFolderEditing").toBool()
                || view->property("renameTargetUri").toString() != expectedNeighbor || !field->hasActiveFocus()) { fail("Tab must edit frozen neighbor after sort, with editor focus"); return; }
        } else if (view->property("newFolderEditing").toBool()) { fail("finished/cancelled workflow left an editor open"); return; }
        if (currentUri() != expected || selected.size() != 1 || selected[0].toObject().value("uri").toString() != expected
            || !rowFor(expected)) { fail("result cursor/selection/visible delegate mismatch"); return; }
        if (continuation && selected[0].toObject().value("identity") != p.neighborReceipt.value("identity")) { fail("continued editor changed frozen neighbor identity"); return; }
        if (scenario == "cancel-after-worker" && (!p.cancelLateInjected
            || selected[0].toObject().value("identity") != p.receipt[0].toObject().value("identity"))) { fail("late cancellation lost committed source identity or missed actual post-worker window"); return; }
        if ((scenario == "focus-valid" || scenario == "latest-pointer") && !filter->hasActiveFocus()) { fail("older completion stole latest outside pointer focus"); return; }
        if (enterLatest && selected[0].toObject().value("identity") != p.receipt[0].toObject().value("identity")) {
            fail("Enter completion changed frozen source identity"); return;
        }
        if (scenario == "rapid-input") {
            auto* focus = window->activeFocusItem();
            while (focus && focus != view) focus = focus->parentItem();
            if (focus != view || filter->hasActiveFocus() || field->hasActiveFocus()) { fail("normal Enter must return focus to content"); return; }
        }
        capture(".result.png", 8); return;
    }
    if (p.stage == 8) {
        if (!ready()) return;
        QJsonObject evidence{{"view", mode}, {"case", scenario}, {"rowsBefore", p.before}, {"rowsAfter", rows()},
            {"sourceReceipt", p.receipt}, {"frozenNeighbor", p.neighbor}, {"currentUri", currentUri()},
            {"preArmSnapshot", p.preArmSnapshot}, {"galleryRenameGeometry", p.galleryRenameGeometry}, {"galleryScrollStates", p.galleryScrollStates},
            {"completionAdmission", p.completionAdmission}, {"firstCompletionFrame", p.firstCompletionFrame},
            {"lateTypeAdmission", p.lateTypeAdmission}, {"lateTypeFirstError", p.lateTypeFirstError},
            {"filterText", filter ? filter->property("text").toString() : QString()},
            {"filterPublication", p.filterPublication}, {"filterPublicationObserved", p.filterPublicationObserved},
            {"retainedVisibleRow", p.retainedVisibleRow},
            {"clearPublication", p.clearPublication}, {"clearedVisibleRow", p.clearedVisibleRow},
            {"rootCurrentIndex", view->property("currentIndex").toInt()},
            {"viewportCurrentIndex", viewport->property("currentIndex").toInt()},
            {"resultFrame", qint64(p.frame)},
            {"galleryCurrentIndex", view->findChild<QQuickItem*>("galleryView")
                ? view->findChild<QQuickItem*>("galleryView")->property("currentIndex").toInt() : -1},
            {"editorSourceReceipt", QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array()},
            {"selected", selection()}, {"editorTarget", view->property("renameTargetUri").toString()},
            {"editorOpen", view->property("newFolderEditing").toBool()}, {"error", owner->property("creationError").toString()},
            {"repeatPendingSeen", p.repeatPendingSeen}, {"repeatLateInjected", p.repeatLateInjected},
            {"cancelLateInjected", p.cancelLateInjected}, {"lateWindow", p.lateWindow},
            {"rapidInputSameDispatch", p.rapidInputSameDispatch},
            {"pointerEvents", p.pointerEvents}, {"finalFocus", focusSnapshot()},
            {"contextMenuObserved", p.contextMenuObserved}, {"contextMenuClosing", p.contextMenuClosing}, {"menuActions", p.menuActions},
            {"emptyRangeDisabledSeen", p.emptyRangeDisabledSeen}, {"nonEmptyRangeEnabledSeen", p.nonEmptyRangeEnabledSeen},
            {"keyboardAfterUndo", p.keyboardAfterUndo}, {"keyboardSelectionSameDispatch", p.keyboardSelectionSameDispatch},
            {"clipboardText", QGuiApplication::clipboard()->text()},
            {"invalidRepeatFirst", p.invalidRepeatFirst}, {"invalidRepeatInjected", p.invalidRepeatInjected},
            {"fieldReadOnly", field && field->property("readOnly").toBool()},
            {"continuationPending", view->findChild<QObject*>("newFolderEditor")
                && view->findChild<QObject*>("newFolderEditor")->property("continuationPending").toBool()},
            {"fieldText", field ? field->property("text").toString() : QString()},
            {"fieldCursor", field ? field->property("cursorPosition").toInt() : -1},
            {"fieldSelectionStart", field ? field->property("selectionStart").toInt() : -1},
            {"fieldSelectionEnd", field ? field->property("selectionEnd").toInt() : -1},
            {"fieldWidth", field ? field->width() : 0}, {"fieldHeight", field ? field->height() : 0},
            {"fieldFocus", field && field->hasActiveFocus()}, {"filterFocus", filter && filter->hasActiveFocus()}};
        QFile output(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(evidence).toJson()) < 0) { fail("evidence write failed"); return; }
        output.close();
        if (enterLatestMenu) {
            if (!completionOwnsFocus() || !completionMenu->property("opened").toBool()) {
                fail("newer filter choice popup did not retain focus through completed result capture"); return;
            }
            p.stage = 41;
            key(Qt::Key_Escape);
            return;
        }
        if (scenario == "next-chain") {
            if (!field || !field->hasActiveFocus() || view->property("renameTargetUri").toString() != p.neighbor) { fail("chain second input not on frozen neighbor editor"); return; }
            key(Qt::Key_A, Qt::ControlModifier);
            for (const auto ch : qEnvironmentVariable("HICS_FM_TEST_RENAME_CHAIN_TYPED")) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
            p.stage = 10; return;
        }
        if (scenario == "programmatic-focus" || scenario == "focus-drag" || scenario == "focus-support" || lateInput) {
            // The immutable result above proves the negative control with filter focus.
            // Cleanup now uses actual editor input rather than sending Escape to the filter.
            p.stage = 14;
            if (!click(field)) { fail("post-evidence cleanup editor click unavailable"); return; }
            return;
        }
        if (view->property("newFolderEditing").toBool()) key(Qt::Key_Escape);
        p.stage = 9; return;
    }
    if (p.stage == 41) {
        if (!ready()) return;
        if (!completionMenu || completionMenu->property("visible").toBool()
            || !completionCombo || !completionCombo->hasActiveFocus()
            || owner != p.owner || view->property("newFolderEditing").toBool()
            || currentUri() != target || selection().size() != 1
            || selection()[0].toObject().value("identity") != p.receipt[0].toObject().value("identity")) {
            fail("real Escape from newer filter choice popup lost committed identity or combo focus"); return;
        }
        QJsonObject evidence{{"menuVisible", false}, {"comboFocus", completionCombo->hasActiveFocus()},
            {"frame", qint64(p.frame)}, {"selected", selection()}, {"currentUri", currentUri()}};
        QFile output(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".menu-closed.json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(evidence).toJson()) < 0) {
            fail("filter popup lifecycle evidence write failed"); return;
        }
        output.close();
        std::fprintf(stderr, "CONTROLLED LIFECYCLE: real Escape closed newer filter mode menu after completion with combo focus\n");
        capture(".menu-closed.png", 9); return;
    }
    if (p.stage == 10) {
        if (!ready()) return;
        if (!view->property("newFolderEditing").toBool() || !field || !field->hasActiveFocus()
            || field->property("text").toString() != qEnvironmentVariable("HICS_FM_TEST_RENAME_CHAIN_TYPED")
            || view->property("renameTargetUri").toString() != p.neighbor || selection().size() != 1
            || selection()[0].toObject().value("identity") != p.neighborReceipt.value("identity")) { fail("second editor input lost frozen neighbor identity"); return; }
        capture(".chain-editor.png", 11); return;
    }
    if (p.stage == 11) {
        if (!ready()) return;
        key(Qt::Key_Return); p.stage = 12; return;
    }
    if (p.stage == 12) {
        if (!ready() || owner->property("creatingDirectory").toBool()) return;
        const auto secondTarget = qEnvironmentVariable("HICS_FM_TEST_RENAME_CHAIN_TARGET");
        const auto selected = selection();
        if (view->property("newFolderEditing").toBool() || owner != p.owner || currentUri() != secondTarget
            || selected.size() != 1 || selected[0].toObject().value("uri").toString() != secondTarget
            || selected[0].toObject().value("identity") != p.neighborReceipt.value("identity") || !rowFor(secondTarget)
            || !owner->property("creationError").toString().isEmpty()) { fail("second real commit did not rename frozen neighbor and restore visible cursor/selection"); return; }
        capture(".chain-result.png", 13); return;
    }
    if (p.stage == 13) {
        if (!ready()) return;
        QJsonObject evidence{{"rowsAfter", rows()}, {"frozenNeighborReceipt", p.neighborReceipt},
            {"currentUri", currentUri()}, {"selected", selection()}, {"editorOpen", view->property("newFolderEditing").toBool()}};
        QFile output(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".chain.json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(evidence).toJson()) < 0) { fail("chain evidence write failed"); return; }
        output.close(); p.stage = 9; return;
    }
    if (p.stage == 14) {
        if (!ready()) return;
        if (field != p.field || !field || !field->hasActiveFocus() || field->property("text").toString() != typed
            || view->property("renameTargetUri").toString() != source || !view->property("newFolderEditing").toBool()
            || owner != p.owner || (!lateInput && selection() != p.receipt)
            || (lateInput && QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array() != p.receipt)) { fail("post-evidence cleanup lost frozen editor before Escape"); return; }
        std::fprintf(stderr, "CLEANUP AFTER EVIDENCE: actual editor click restores focus before editor Escape\n");
        key(Qt::Key_Escape); p.stage = 9; return;
    }
    if (p.stage == 15) {
        if (!ready()) return;
        // Observe Qt's actual field context menu, never invoke its open/close API.
        // Offscreen Qt mouse injection does not establish native Wayland/IME coverage.
        for (auto* popup : window->contentItem()->findChildren<QObject*>()) {
            if (popup->inherits("QQuickMenu") && popup->property("visible").toBool()) p.contextMenu = popup;
        }
        if (!p.contextMenu) {
            for (auto* popup : root->findChildren<QObject*>())
                if (popup->inherits("QQuickMenu") && popup->property("visible").toBool()) p.contextMenu = popup;
        }
        if (!p.contextMenu) { fail("real field right click did not expose an observable Qt context menu; native menu coverage unproved"); return; }
        if (field != p.field || !view->property("newFolderEditing").toBool()
            || field->property("text").toString() != typed || selection() != p.receipt
            || view->property("renameTargetUri").toString() != source
            || owner->property("creatingDirectory").toBool()) { fail("opening field context menu discarded or committed frozen draft"); return; }
        p.contextMenuObserved = true;
        auto* menuWindow = QGuiApplication::focusWindow();
        if (!menuWindow) { fail("observable context menu has no focused window for real Escape"); return; }
        QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier), release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier);
        QCoreApplication::sendEvent(menuWindow, &press); QCoreApplication::sendEvent(menuWindow, &release);
        p.stage = 16; return;
    }
    if (p.stage == 16) {
        if (!ready()) return;
        if (p.contextMenuClosing.isEmpty()) {
            p.contextMenuClosing = QJsonObject{{"frame", qint64(p.frame)},
                {"visible", p.contextMenu && p.contextMenu->property("visible").toBool()},
                {"opened", p.contextMenu && p.contextMenu->property("opened").toBool()},
                {"fieldFocus", field && field->hasActiveFocus()}, {"fieldText", field ? field->property("text").toString() : QString()},
                {"editorOpen", view->property("newFolderEditing").toBool()},
                {"editorTarget", view->property("renameTargetUri").toString()}, {"sourceReceipt", selection()}};
            if (!field || field != p.field || !field->hasActiveFocus() || field->property("text").toString() != typed
                || !view->property("newFolderEditing").toBool() || view->property("renameTargetUri").toString() != source
                || selection() != p.receipt || owner != p.owner
                || (p.contextMenu && p.contextMenu->property("opened").toBool())) {
                fail("Escape first closing frame must return intact source editor focus with menu opened=false"); return;
            }
        }
        // Popup.visible remains true through its M3 exit. The input/focus verdict
        // above belongs to the first closing frame; only lifecycle completion waits.
        if (p.contextMenu && p.contextMenu->property("visible").toBool()) return;
        p.stage = 7; return;
    }
    if (p.stage == 22) {
        // Diagnostic capture of the actual first menu; action readiness and all
        // functional assertions resume unchanged, without an animation wait.
        p.stage = 18; return;
    }
    if (p.stage == 20) {
        if (!ready()) return;
        if (!field || field != p.field || !field->hasActiveFocus() || field->property("text").toString() != typed
            || selection() != p.receipt || currentUri() != source || owner != p.owner
            || owner->property("creationError").toString() != p.invalidRepeatFirst.value("error").toString()) {
            fail("first invalid error changed before second actual unchanged submission"); return;
        }
        p.invalidRepeatInjected = true;
        p.stage = 7;
        if (scenario == "focus-invalid-repeat") {
            if (!click(filter)) { fail("second actual invalid outside filter click unavailable"); return; }
        } else key(Qt::Key_Tab);
        std::fprintf(stderr, "CONTROLLED REPEAT: second actual %s with unchanged invalid draft and identical prior validation error\n",
            scenario == "focus-invalid-repeat" ? "filter click" : "Tab");
        return;
    }
    if (p.stage == 17) {
        if (!ready()) return;
        if (!field || field != p.field || !field->hasActiveFocus() || !view->property("newFolderEditing").toBool()
            || owner != p.owner || owner->property("creatingDirectory").toBool() || selection() != p.receipt
            || currentUri() != source || view->property("renameTargetUri").toString() != source
            || QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array() != p.receipt) {
            fail("menu action sequence lost frozen editor/source before real right click"); return;
        }
        p.contextMenu.clear();
        if (!click(field, Qt::RightButton)) { fail("menu sequence actual field right click unavailable"); return; }
        p.stage = 18; return;
    }
    if (p.stage == 18) {
        if (!ready()) return;
        for (auto* popup : root->findChildren<QObject*>())
            if (popup->inherits("QQuickMenu") && popup->property("visible").toBool()) p.contextMenu = popup;
        if (!p.contextMenu) {
            for (auto* popup : window->contentItem()->findChildren<QObject*>())
                if (popup->inherits("QQuickMenu") && popup->property("visible").toBool()) p.contextMenu = popup;
        }
        if (!p.contextMenu) { fail("actual field right click did not expose action menu"); return; }
        if (!p.contextMenu->property("opened").toBool()) return;
        p.contextMenuObserved = true;
        if (p.menuStep == 0 && !p.textMenuCaptured) {
            p.textMenuCaptured = true;
            capture(".text-menu.png", 22); return;
        }
        const QStringList actions{QStringLiteral("SelectAll"), QStringLiteral("Copy"), QStringLiteral("Cut"),
            QStringLiteral("Paste"), QStringLiteral("Undo"), QStringLiteral("Redo"), QStringLiteral("SelectAll"),
            QStringLiteral("Delete"), QStringLiteral("Undo"), QStringLiteral("SelectAll"), QStringLiteral("Copy")};
        if (p.menuStep < 0 || p.menuStep >= actions.size()) { fail("menu action sequence index invalid"); return; }
        const bool writable = !field->property("readOnly").toBool();
        // Qt 6.12 can expose stale selectedText after Delete/Undo while the
        // authoritative selection range is empty. Commands act on the range.
        const bool selected = field->property("selectionStart").toInt() < field->property("selectionEnd").toInt();
        const QList<QPair<QString, bool>> expectedEnabled{
            {QStringLiteral("Undo"), writable && field->property("canUndo").toBool()},
            {QStringLiteral("Redo"), writable && field->property("canRedo").toBool()},
            {QStringLiteral("Cut"), writable && selected}, {QStringLiteral("Copy"), selected},
            {QStringLiteral("Paste"), writable && field->property("canPaste").toBool()},
            {QStringLiteral("Delete"), writable && selected},
            {QStringLiteral("SelectAll"), !field->property("text").toString().isEmpty()}};
        auto liveMenuItem = [&](const QString& name) -> QQuickItem* {
            const int count = p.contextMenu->property("count").toInt();
            if (count < 0 || count > 100) return nullptr;
            QQuickItem* found = nullptr;
            for (int index = 0; index < count; ++index) {
                QQuickItem* item = nullptr;
                if (!QMetaObject::invokeMethod(p.contextMenu.data(), "itemAt", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index))) return nullptr;
                if (item && item->objectName() == name) {
                    if (found) return nullptr; // Ambiguous identities never choose a stale duplicate.
                    found = item;
                }
            }
            return found;
        };
        auto parentChain = [&](QQuickItem* item) {
            QJsonArray chain;
            for (auto* node = item; node && chain.size() < 32; node = node->parentItem()) {
                chain.append(QJsonObject{{"objectName", node->objectName()},
                    {"class", QString::fromLatin1(node->metaObject()->className())},
                    {"enabled", node->isEnabled()}, {"visible", node->isVisible()}, {"frame", rectJson(frameRect(node))}});
            }
            return chain;
        };
        QJsonObject enabledReceipt, lookupReceipt, fieldBefore;
        for (const auto* property : {"text", "selectedText", "cursorPosition", "selectionStart", "selectionEnd", "readOnly", "canUndo", "canRedo", "canPaste"})
            fieldBefore.insert(QString::fromLatin1(property), QJsonValue::fromVariant(field->property(property)));
        bool enabledMismatch = false;
        for (const auto& entry : expectedEnabled) {
            const auto name = QStringLiteral("renameText")+entry.first+QStringLiteral("Action");
            auto* action = liveMenuItem(name);
            auto* oldLookup = p.contextMenu->findChild<QQuickItem*>(name);
            if (action != oldLookup)
                qWarning() << "rename-menu live itemAt differs from findChild" << "step" << p.menuStep << name
                    << "live" << action << "findChild" << oldLookup;
            enabledReceipt.insert(entry.first, action ? QJsonValue(action->isEnabled()) : QJsonValue());
            lookupReceipt.insert(entry.first, QJsonObject{{"sameObject", action == oldLookup},
                {"liveAddress", QString::number(quintptr(action), 16)}, {"findChildAddress", QString::number(quintptr(oldLookup), 16)},
                {"expectedEnabled", entry.second}, {"liveParentChain", parentChain(action)}, {"findChildParentChain", parentChain(oldLookup)}});
            if (!action || action->isEnabled() != entry.second) enabledMismatch = true;
        }
        if (enabledMismatch) {
            const QJsonObject diagnostic{{"step", p.menuStep}, {"requestedAction", actions[p.menuStep]},
                {"field", fieldBefore}, {"actualEnabled", enabledReceipt}, {"lookup", lookupReceipt}};
            qWarning().noquote() << "rename-menu exact enabled diagnostic" << QJsonDocument(diagnostic).toJson(QJsonDocument::Compact);
            fail("actual live text menu action enabled state disagrees with exact field semantics"); return;
        }
        const bool rangeCommandsEnabled = enabledReceipt.value("Cut").toBool()
            && enabledReceipt.value("Copy").toBool() && enabledReceipt.value("Delete").toBool();
        const bool rangeCommandsDisabled = !enabledReceipt.value("Cut").toBool()
            && !enabledReceipt.value("Copy").toBool() && !enabledReceipt.value("Delete").toBool();
        p.emptyRangeDisabledSeen = p.emptyRangeDisabledSeen || (!selected && rangeCommandsDisabled);
        p.nonEmptyRangeEnabledSeen = p.nonEmptyRangeEnabledSeen || (selected && writable && rangeCommandsEnabled);
        auto* action = liveMenuItem(QStringLiteral("renameText")+actions[p.menuStep]+QStringLiteral("Action"));
        QJsonObject receipt{{"step", p.menuStep}, {"action", actions[p.menuStep]}, {"enabled", enabledReceipt},
            {"fieldBefore", fieldBefore}, {"lookup", lookupReceipt},
            {"selectionRangeNonEmpty", selected},
            {"textBefore", field->property("text").toString()}, {"clipboardBefore", QGuiApplication::clipboard()->text()},
            {"sourceReceipt", p.receipt}};
        if (!click(action)) { fail("real enabled text menu action frame unavailable"); return; }
        p.menuActions.append(receipt);
        p.stage = 19; return;
    }
    if (p.stage == 19) {
        if (!ready()) return;
        if (p.contextMenu && p.contextMenu->property("visible").toBool()) return;
        const bool empty = p.menuStep == 2 || p.menuStep == 4 || p.menuStep == 7;
        const auto expectedText = empty ? QString() : typed;
        const auto clipboard = p.menuStep == 0 ? QStringLiteral("rename-menu-seed") : typed;
        const bool allSelected = p.menuStep == 0 || p.menuStep == 1 || p.menuStep == 6 || p.menuStep == 9 || p.menuStep == 10;
        if (!field || field != p.field || !field->hasActiveFocus() || field->property("text").toString() != expectedText
            || QGuiApplication::clipboard()->text() != clipboard || !view->property("newFolderEditing").toBool()
            || owner != p.owner || owner->property("creatingDirectory").toBool() || selection() != p.receipt
            || currentUri() != source || view->property("renameTargetUri").toString() != source
            || QJsonDocument::fromJson(view->property("entryEditSourceSnapshot").toString().toUtf8()).array() != p.receipt
            || !owner->property("creationError").toString().isEmpty()
            || (allSelected && (field->property("selectionStart").toInt() != 0 || field->property("selectionEnd").toInt() != typed.size()))) {
            qWarning() << "rename-menu result mismatch step" << p.menuStep << "expectedText" << expectedText
                << "actualText" << (field ? field->property("text") : QVariant()) << "focus" << window->activeFocusItem()
                << "clipboard" << QGuiApplication::clipboard()->text();
            fail("real text menu command lost focus, expected edit/clipboard, or frozen source"); return;
        }
        auto receipt = p.menuActions.last().toObject();
        receipt.insert("textAfter", field->property("text").toString());
        receipt.insert("clipboardAfter", QGuiApplication::clipboard()->text());
        receipt.insert("focusAfter", focusSnapshot());
        receipt.insert("selectionStart", field->property("selectionStart").toInt());
        receipt.insert("selectionEnd", field->property("selectionEnd").toInt());
        p.menuActions.replace(p.menuActions.size()-1, receipt);
        if (++p.menuStep == 11) {
            if (!p.emptyRangeDisabledSeen || !p.nonEmptyRangeEnabledSeen) {
                fail("text menu sequence must prove disabled empty range and enabled nonempty range commands"); return;
            }
            std::fprintf(stderr, "CONTROLLED MENU: real SelectAll Copy Cut Paste Undo Redo SelectAll Delete Undo SelectAll Copy preserved frozen rename source\n");
            p.stage = 7;
        } else p.stage = 17;
        return;
    }
    if (p.stage == 9) {
        if (!ready() || view->property("newFolderEditing").toBool() || owner->property("creatingDirectory").toBool()) return;
        std::fprintf(stderr, "PASS: rename workflow view=%s case=%s actual keys/pointer and frozen identity/current/delegate\n", qPrintable(mode), qPrintable(scenario));
        p.stage = -1; QCoreApplication::exit(0); return;
    }
    return;
}
