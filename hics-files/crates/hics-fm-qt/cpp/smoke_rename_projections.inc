// Actual Ctrl1/3/5 + F2/menu + wheel input; the Python driver verifies the complete disk namespace and journal.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_PROJECTIONS") == 1) {
    static int stage = 0, barrierStage = -1, wheels = 0, revealWheels = 0, densityKeys = 0;
    static quint64 frame = 0, barrier = 0;
    static bool connected = false, dispatching = false, compactSent = false, supersessionSetup = false;
    static QElapsedTimer deadline;
    static ulong pointerTime = 2400000;
    static QPointer<QQuickItem> savedField;
    static QPointer<QObject> savedOwner;
    static QPointer<QObject> focusTrace;
    static QPointer<QObject> menuPointerTrace;
    static QPointer<QQuickItem> supersessionField;
    static QString supersessionDraft;
    static QJsonValue savedIdentity;
    static qreal initialY = 0;
    static bool anchorPositioned = false, selectedAnchorPositioned = false;
    static QRectF beforeNameSlot;
    static qreal beforeNameBaseline = 0;
    static int savedCursor = -1, savedSelectionStart = -1, savedSelectionEnd = -1;
    if (!deadline.isValid()) deadline.start();
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "rename-projections stage=%d wheels=%d: %s\n", stage, wheels, why);
        stage = -1; QCoreApplication::exit(905);
    };
    if (stage < 0) return;
    if (deadline.elapsed() > 35000) {
        auto* pendingView = root->findChild<QQuickItem*>("folderView");
        auto* pendingField = root->findChild<QQuickItem*>("newFolderName");
        auto* pendingMenu = root->findChild<QObject*>("fileContextMenu");
        qWarning() << "rename-projections deadline state" << "field" << pendingField
            << "fieldFocus" << (pendingField && pendingField->hasActiveFocus())
            << "editing" << (pendingView ? pendingView->property("newFolderEditing") : QVariant())
            << "menuOpened" << (pendingMenu ? pendingMenu->property("opened") : QVariant())
            << "menuVisible" << (pendingMenu ? pendingMenu->property("visible") : QVariant())
            << "focus" << window->activeFocusItem()
            << "owner" << (pendingView ? pendingView->property("entryEditOwner") : QVariant())
            << "activeOwner" << (pendingView ? pendingView->property("activeDirectoryModel") : QVariant())
            << "targetUri" << (pendingView ? pendingView->property("renameTargetUri") : QVariant());
        fail("own deadline"); return;
    }
    auto* view = root->findChild<QQuickItem*>("folderView");
    if (!view) { fail("missing FileView"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    // Switching settles the view model before the visual crossfade finishes.
    // Geometry and captures must observe the live projection after that transition.
    auto* crossfade = view->findChild<QObject*>("viewContentCrossfade");
    if (crossfade && crossfade->property("running").toBool()) return;
    auto ready = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frame; window->update(); return false; }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    auto capture = [&](const QString& suffix, int nextStage) {
        stage = 90; // Input remains suspended until this frame's image is saved.
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("frame capture unavailable"); return; }
        const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix;
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, path, nextStage] {
            const bool saved = m_copyJobGrab->saveToFile(path);
            m_copyJobGrab.clear();
            if (!saved) { stage = -1; QCoreApplication::exit(906); return; }
            stage = nextStage;
        });
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto visible = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center();
        const bool diagnoseMenu = item->objectName() == "entryRenameAction";
        if (diagnoseMenu && !menuPointerTrace) {
            struct RenameMenuPointerTrace final : QObject {
                QPointer<QQuickAbstractButton> button;
                QPointer<QQuickWindow> window;
                int events = 0;
                RenameMenuPointerTrace(QObject* parent, QQuickAbstractButton* observed, QQuickWindow* sceneWindow)
                    : QObject(parent), button(observed), window(sceneWindow) {
                    button->installEventFilter(this);
                    QObject::connect(observed,&QQuickAbstractButton::pressedChanged,this,[this] { dump("pressedChanged"); });
                    QObject::connect(observed,&QQuickAbstractButton::canceled,this,[this] { dump("canceled"); });
                    QObject::connect(observed,&QQuickAbstractButton::released,this,[this] { dump("released"); });
                    QObject::connect(observed,&QQuickAbstractButton::clicked,this,[this] { dump("clicked"); });
                    dump("installed");
                }
                void dump(const char* event, QMouseEvent* mouse = nullptr) {
                    if (++events > 32 || !button || !window) return;
                    qWarning() << "rename-projections native menu pointer trace" << events << event
                        << "buttonObject" << button.data() << "window" << window.data()
                        << "pressed" << button->isPressed() << "down" << button->isDown()
                        << "mouseGrabber" << window->mouseGrabberItem()
                        << "mouseButton" << (mouse ? int(mouse->button()) : -1)
                        << "mouseButtons" << (mouse ? int(mouse->buttons()) : -1)
                        << "localPosition" << (mouse ? mouse->position() : QPointF())
                        << "scenePosition" << (mouse ? mouse->scenePosition() : QPointF());
                }
                bool eventFilter(QObject* watched, QEvent* event) override {
                    if (watched == button) {
                        if (event->type() == QEvent::MouseButtonPress || event->type() == QEvent::MouseButtonRelease)
                            dump(event->type() == QEvent::MouseButtonPress ? "nativeMousePress" : "nativeMouseRelease",static_cast<QMouseEvent*>(event));
                        else if (event->type() == QEvent::UngrabMouse) dump("UngrabMouse");
                    }
                    return QObject::eventFilter(watched,event);
                }
            };
            if (auto* button = qobject_cast<QQuickAbstractButton*>(item))
                menuPointerTrace = new RenameMenuPointerTrace(this,button,window);
            else qWarning() << "rename-projections entryRenameAction is not native AbstractButton" << item->metaObject()->className();
        }
        auto menuClickState = [&](const char* phase, QEvent::Type type, bool accepted) {
            if (!diagnoseMenu) return;
            qWarning() << "rename-projections entryRenameAction click event" << phase << "type" << int(type)
                << "fixedPoint" << point << "initialVisibleCenter" << visible.center()
                << "actualFrame" << item->mapRectToScene(QRectF(0,0,item->width(),item->height()))
                << "pressed" << item->property("pressed") << "down" << item->property("down")
                << "hovered" << item->property("hovered") << "activeFocus" << item->hasActiveFocus()
                << "enabled" << item->isEnabled() << "visible" << item->isVisible() << "accepted" << accepted;
        };
        pointerTime += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            menuClickState("before",type,false);
            QMouseEvent event(type, point, window->mapToGlobal(point), type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(pointerTime++);
            QCoreApplication::sendEvent(window, &event);
            menuClickState("after",type,event.isAccepted());
        }
        return true;
    };
    auto objectValue = [](const QVariant& value) -> QObject* {
        if (auto* object = value.value<QObject*>()) return object;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* owner = objectValue(view->property("activeDirectoryModel"));
    if (!owner || owner->property("busy").toBool() || owner->property("refreshing").toBool()
        || owner->property("sorting").toBool()) return;
    const auto mode = qEnvironmentVariable("HICS_FM_TEST_RENAME_PROJECTION");
    auto* viewport = qobject_cast<QQuickItem*>(objectValue(view->property("renameViewport")));
    const bool adversarialAnchor = !qEnvironmentVariable("HICS_FM_TEST_GALLERY_ANCHOR").isEmpty();
    const int sourceIndex = adversarialAnchor ? 8 : 0;
    const bool horizontal = mode == "gallery";
    const char* axis = horizontal ? "contentX" : "contentY";
    const auto extent = viewport ? (horizontal ? viewport->width() : viewport->height()) : 0;
    auto* field = view->findChild<QQuickItem*>("newFolderName");
    auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
    const auto source = qEnvironmentVariable("HICS_FM_TEST_RENAME_SOURCE");
    const auto typed = qEnvironmentVariable("HICS_FM_TEST_RENAME_TYPED");
    const auto scenario = qEnvironmentVariable("HICS_FM_TEST_RENAME_CASE");
    auto stable = [&] {
        return savedField && savedField == field && view->property("newFolderEditing").toBool()
            && field->property("text").toString() == typed
            && field->property("cursorPosition").toInt() == savedCursor
            && field->property("selectionStart").toInt() == savedSelectionStart
            && field->property("selectionEnd").toInt() == savedSelectionEnd && editor
            && editor->property("targetUri").toString() == source
            && objectValue(view->property("entryEditOwner")) == owner;
    };
    auto centeredActions = [&] {
        auto* surface = view->findChild<QQuickItem*>("renameActionSurface");
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,sourceIndex));
        if (!surface || !field || !row) { fail("action centering oracle missing actual surface/field/source row"); return false; }
        const auto actionFrame = surface->mapRectToScene(QRectF(0,0,surface->width(),surface->height()));
        const auto rowFrame = row->mapRectToScene(QRectF(0,0,row->width(),row->height()));
        // Identify above/below placement from independent actual frames. Beside
        // and inline arrangements do not share the vertical-stack centering rule.
        if (!adversarialAnchor && actionFrame.bottom() > rowFrame.top()+1 && actionFrame.top() < rowFrame.bottom()-1) return true;
        const auto fieldFrame = field->mapRectToScene(QRectF(0,0,field->width(),field->height()));
        const auto pane = view->mapRectToScene(QRectF(0,0,view->width(),view->height()))
            .intersected(QRectF(0,0,window->width(),window->height()));
        auto bounds = pane;
        if (adversarialAnchor) {
            auto* gallery = view->findChild<QQuickItem*>("galleryView");
            auto* slot = gallery ? qobject_cast<QQuickItem*>(objectValue(gallery->property("renameActionSlot"))) : nullptr;
            if (!slot) { fail("Gallery actual toolbar slot unavailable"); return false; }
            bounds = bounds.intersected(slot->mapRectToScene(QRectF(0,0,slot->width(),slot->height())));
            for (auto* parent = slot->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) bounds = bounds.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            // Short Gallery uses only the source card's icon region.
            if (bounds.isEmpty() || bounds.bottom() > fieldFrame.top()) {
                bounds = pane.intersected(rowFrame).intersected(viewport->mapRectToScene(QRectF(0,0,viewport->width(),viewport->height())));
                for (auto* parent = viewport->parentItem(); parent; parent = parent->parentItem())
                    if (parent->clip()) bounds = bounds.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            }
        }
        const auto minimum = bounds.left()+actionFrame.width()/2;
        const auto maximum = bounds.right()-actionFrame.width()/2;
        if (minimum > maximum) { fail("action surface wider than actual pane"); return false; }
        const auto expectedCenter = qBound(minimum,fieldFrame.center().x(),maximum);
        qWarning() << "rename-projections stacked action centering" << "action" << actionFrame
            << "field" << fieldFrame << "sourceRow" << rowFrame << "pane" << pane << "actualClampBounds" << bounds << "expectedCenterX" << expectedCenter;
        if (qAbs(actionFrame.center().x()-expectedCenter) > 1) {
            fail("above/below action surface is not centered on actual field within pane clamp"); return false;
        }
        return true;
    };
    auto readableSupport = [&] {
        auto* support = view->findChild<QQuickItem*>("renameSupportScroll");
        if (!support || !support->isVisible()) return true;
        auto* content = qobject_cast<QQuickItem*>(objectValue(support->property("contentItem")));
        QQuickItem* label = nullptr;
        const auto error = owner->property("creationError").toString();
        for (auto* candidate : support->findChildren<QQuickItem*>()) {
            if (candidate->isVisible() && candidate->property("font").isValid()
                && (error.isEmpty() ? candidate->objectName() == "byteRenameHint"
                                    : candidate->property("text").toString() == error)) { label = candidate; break; }
        }
        auto* actionSurface = view->findChild<QQuickItem*>("renameActionSurface");
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,sourceIndex));
        if (!content || !label || !actionSurface || !row) { fail("support oracle missing actual content/label/action surface/source row"); return false; }
        const auto supportFrame = support->mapRectToScene(QRectF(0,0,support->width(),support->height()));
        const auto rowFrame = row->mapRectToScene(QRectF(0,0,row->width(),row->height()));
        const auto actionFrame = actionSurface->mapRectToScene(QRectF(0,0,actionSurface->width(),actionSurface->height()));
        auto available = view->mapRectToScene(QRectF(0,0,view->width(),view->height()))
            .intersected(QRectF(0,0,window->width(),window->height()));
        for (auto* parent = support->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) available = available.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
        const auto lineHeight = QFontMetricsF(label->property("font").value<QFont>()).height();
        qWarning() << "rename-projections support readability" << "supportFrame" << supportFrame
            << "contentHeight" << content->height() << "lineHeight" << lineHeight
            << "sourceRow" << rowFrame << "actionSurface" << actionFrame << "available" << available
            << "overflow" << (content->property("contentHeight").toReal() > content->height());
        if (content->height()+1 < lineHeight || !available.adjusted(-1,-1,1,1).contains(supportFrame)
            || supportFrame.intersects(rowFrame) || supportFrame.intersects(actionFrame)) {
            fail("support is unreadably short, clipped, or overlaps source row/action surface"); return false;
        }
        // Overflow is recorded only; this probe does not claim the tail was read.
        return true;
    };
    auto wheel = [&](int direction) {
        auto viewportFrame = viewport->mapRectToScene(QRectF(0,0,viewport->width(),viewport->height()))
            .intersected(QRectF(0,0,window->width(),window->height()));
        for (auto* parent = viewport->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) viewportFrame = viewportFrame.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
        QList<QRectF> uncovered{viewportFrame};
        QList<QRectF> blockers;
        for (const auto* name : {"newFolderName","createFolderConfirm","createFolderCancel","renameSupportScroll"}) {
            auto* item = view->findChild<QQuickItem*>(name);
            if (!item || !item->isVisible()) continue;
            auto blocked = item->mapRectToScene(QRectF(0,0,item->width(),item->height()));
            for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) blocked = blocked.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            if (blocked.isEmpty()) continue;
            blockers.push_back(blocked);
            QList<QRectF> remaining;
            for (const auto& rectangle : uncovered) {
                const auto intersection = rectangle.intersected(blocked);
                if (intersection.isEmpty()) { remaining.push_back(rectangle); continue; }
                // Partition around the real overlay frame; no assumed icon-strip
                // width, caption offset, or support placement enters input routing.
                remaining.push_back(QRectF(rectangle.left(),rectangle.top(),intersection.left()-rectangle.left(),rectangle.height()));
                remaining.push_back(QRectF(intersection.right(),rectangle.top(),rectangle.right()-intersection.right(),rectangle.height()));
                remaining.push_back(QRectF(intersection.left(),rectangle.top(),intersection.width(),intersection.top()-rectangle.top()));
                remaining.push_back(QRectF(intersection.left(),intersection.bottom(),intersection.width(),rectangle.bottom()-intersection.bottom()));
            }
            uncovered = remaining;
        }
        QRectF target;
        for (const auto& rectangle : uncovered)
            if (rectangle.width() >= 4 && rectangle.height() >= 4
                && rectangle.width()*rectangle.height() > target.width()*target.height()) target = rectangle;
        if (target.isEmpty()) {
            qWarning() << "rename-projections wheel has no uncovered input area" << "viewport" << viewportFrame << "blockers" << blockers;
            fail("no actual uncovered viewport area for physical wheel"); return;
        }
        const auto point = target.center();
        // A real wheel gesture follows pointer entry. The window delivery agent must
        // see the hover target; the previously focused editor is elsewhere.
        static ulong timestamp = 2100000;
        timestamp += 100;
        const auto global = window->mapToGlobal(point);
        QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(timestamp);
        QCoreApplication::sendEvent(window, &hover);
        const int angle = adversarialAnchor && stage == 5 ? 120 : 1200;
        QWheelEvent event(point, global, QPoint(), horizontal ? QPoint(direction * angle, 0) : QPoint(0, direction * angle), Qt::NoButton,
            Qt::NoModifier, Qt::NoScrollPhase, false);
        event.setTimestamp(timestamp + 1);
        event.setAccepted(false);
        const auto beforeY = viewport->property(axis).toReal();
        const bool delivered = QCoreApplication::sendEvent(window, &event);
        ++wheels;
        // Observe a subsequent rendered frame and the Flickable's actual motion
        // completion before another wheel gesture, rather than resetting its motion.
        barrierStage = -1;
        if (wheels == 1 || wheels % 10 == 0) {
            QString ancestors;
            for (auto* item = viewport; item; item = item->parentItem()) {
                ancestors += QStringLiteral("%1(%2 enabled=%3 visible=%4) <- ")
                    .arg(item->objectName(), QString::fromLatin1(item->metaObject()->className()))
                    .arg(item->isEnabled()).arg(item->isVisible());
            }
            auto* hit = window->contentItem();
            while (auto* child = hit->childAt(hit->mapFromScene(point).x(), hit->mapFromScene(point).y())) hit = child;
            qWarning() << "rename-projections wheel diagnostic" << "stage" << stage << "wheel" << wheels
                << "point" << point << "uncoveredTarget" << target << "blockers" << blockers << "global" << global << "sendEvent" << delivered << "accepted" << event.isAccepted()
                << "beforeY" << beforeY << "afterY" << viewport->property(axis) << "initialY" << initialY
                << "height" << viewport->height() << "contentHeight" << viewport->property("contentHeight")
                << "interactive" << viewport->property("interactive") << "enabled" << viewport->isEnabled()
                << "visible" << viewport->isVisible() << "moving" << viewport->property("moving")
                << "hit" << hit->objectName() << hit->metaObject()->className() << "ancestors" << ancestors;
        }
    };
    if (stage == 0) {
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_FOCUS_SUPERSESSION") == 1 && !supersessionSetup) {
            auto* bar = root->findChild<QObject*>("filterBar");
            if (!bar || !QMetaObject::invokeMethod(bar,"open")) { fail("controlled FilterBar.open setup unavailable"); return; }
            supersessionSetup = true; barrierStage = -1;
            std::fprintf(stderr,"CONTROLLED SETUP: FilterBar.open exposes empty filter input before menu; supersession later uses real click\n");
            return;
        }
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_FOCUS_SUPERSESSION") == 1) {
            auto* input = root->findChild<QQuickItem*>("filterNeedle");
            if (!input || !input->property("text").toString().isEmpty()) {
                fail("supersession setup requires unchanged empty filter text"); return;
            }
        }
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../rename-projections-fixture")) { fail("not owned fixture"); return; }
        auto* initial = view->findChild<QQuickItem*>("listViewport");
        QQuickItem* row = nullptr;
        if (!initial || !QMetaObject::invokeMethod(initial, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0)) || !row || !ready()) return;
        stage = 1;
        if (!click(row)) { fail("initial row unavailable"); return; }
        key(mode == "icons" ? Qt::Key_1 : mode == "columns" ? Qt::Key_3 : Qt::Key_5, Qt::ControlModifier);
        return;
    }
    if (!viewport) return;
    if (mode == "columns" && stage > 0 && stage != 90
        && viewport->metaObject()->indexOfMethod("itemAtIndex(int)") < 0) {
        // A null viewport is allowed while loading. A loaded private model plus
        // a settled frame must expose its actual row view, never the wrapper.
        if (!ready() || owner->property("count").toInt() <= 0) return;
        qWarning() << "rename-projections invalid Columns renameViewport"
            << viewport->objectName() << viewport->metaObject()->className()
            << "owner" << owner << owner->metaObject()->className()
            << "count" << owner->property("count") << "busy" << owner->property("busy")
            << "columnsActive" << view->property("columnsActive") << "rawViewport" << view->property("renameViewport");
        fail("loaded Columns renameViewport is not an actual itemAtIndex row view"); return;
    }
    if (stage == 14) {
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_FOCUS_SUPERSESSION") == 1 && supersessionField) {
            if (!ready()) return;
            auto* filterInput = root->findChild<QQuickItem*>("filterNeedle");
            auto* menu = root->findChild<QObject*>("fileContextMenu");
            if (!filterInput || !filterInput->hasActiveFocus() || !supersessionField || field != supersessionField
                || owner != savedOwner || objectValue(view->property("entryEditOwner")) != savedOwner
                || !view->property("newFolderEditing").toBool() || editor->property("targetUri").toString() != source
                || field->property("text").toString() != supersessionDraft) {
                qWarning() << "rename-projections focus supersession failure" << "filterFocus" << (filterInput && filterInput->hasActiveFocus())
                    << "activeFocus" << window->activeFocusItem() << "menuVisible" << (menu ? menu->property("visible") : QVariant());
                fail("older rename/menu callback stole newer filter-field focus or changed frozen editor"); return;
            }
            if (!menu || menu->property("visible").toBool()) return;
            std::fprintf(stderr,"PASS: newer real filter-field click supersedes deferred rename/menu focus; controlled return to rename field follows\n");
            field->forceActiveFocus(); stage = 2; return;
        }
        if (!ready()) return;
        stage = 1; return;
    }
    if (stage == 1) {
        if (mode == "icons" && qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1 && !compactSent) {
            if (!ready()) return;
            const auto level = view->property("zoomLevel");
            if (!level.isValid() || level.toInt() < 0) { fail("Icons zoom level unavailable"); return; }
            if (level.toInt() > 0) {
                if (++densityKeys > 12) { fail("physical Ctrl-minus did not reach minimum Icons zoom"); return; }
                qWarning() << "rename-projections compact Icons Ctrl-minus" << densityKeys << "zoomLevel" << level;
                stage = 14; key(Qt::Key_Minus, Qt::ControlModifier); return;
            }
            compactSent = true;
            qWarning() << "rename-projections compact Icons minimum reached" << "zoomLevel" << level << "keys" << densityKeys;
        }
        if (mode == "gallery") {
            auto* scroll = view->findChild<QQuickItem*>("galleryScroll");
            auto* flick = scroll ? qobject_cast<QQuickItem*>(objectValue(scroll->property("contentItem"))) : nullptr;
            if (!scroll || !flick) { fail("Gallery outer scroll unavailable"); return; }
            if (!ready() || flick->property("moving").toBool()) return;
            auto available = scroll->mapRectToScene(QRectF(0,0,scroll->width(),scroll->height()))
                .intersected(view->mapRectToScene(QRectF(0,0,view->width(),view->height())))
                .intersected(QRectF(0,0,window->width(),window->height()));
            for (auto* parent = scroll->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) available = available.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            const auto ribbon = viewport->mapRectToScene(QRectF(0,0,viewport->width(),viewport->height()));
            if (!available.adjusted(-1,-1,1,1).contains(ribbon)) {
                if (++revealWheels > 8) { fail("real outer wheel did not reveal Gallery ribbon"); return; }
                // The outer toolbar contains no nested Flickable. The preview
                // body does, including at its right edge, so enter above it.
                // A large ordinary wheel gesture should reveal the whole ribbon.
                const auto point = QPointF(available.center().x(), available.top()+16);
                auto* hit = window->contentItem();
                while (auto* child = hit->childAt(hit->mapFromScene(point).x(),hit->mapFromScene(point).y())) hit = child;
                QString hitChain;
                for (auto* item = hit; item; item = item->parentItem())
                    hitChain += QStringLiteral("%1(%2) <- ").arg(item->objectName(),QString::fromLatin1(item->metaObject()->className()));
                const auto global = window->mapToGlobal(point);
                static ulong revealTimestamp = 1700000;
                revealTimestamp += 100;
                QMouseEvent hover(QEvent::MouseMove,point,global,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
                hover.setTimestamp(revealTimestamp); QCoreApplication::sendEvent(window,&hover);
                QWheelEvent event(point,global,QPoint(),QPoint(0,-12000),Qt::NoButton,Qt::NoModifier,Qt::NoScrollPhase,false);
                event.setTimestamp(revealTimestamp+1); event.setAccepted(false);
                QCoreApplication::sendEvent(window,&event);
                qWarning() << "rename-projections Gallery outer reveal wheel" << revealWheels
                    << "point" << point << "available" << available << "ribbon" << ribbon
                    << "contentY" << flick->property("contentY") << "contentHeight" << flick->property("contentHeight")
                    << "accepted" << event.isAccepted() << "deepestHit" << hit->objectName()
                    << hit->metaObject()->className() << "hitChain" << hitChain;
                barrierStage = -1; return;
            }
        }
        if (adversarialAnchor && !anchorPositioned) {
            if (!ready()) return;
            // Controlled geometry setup, not a claim of a physical scroll repro.
            QMetaObject::invokeMethod(viewport, "positionViewAtIndex", Q_ARG(int, sourceIndex), Q_ARG(int, 2));
            QQuickItem* target = nullptr;
            QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,target),Q_ARG(int,sourceIndex));
            if (!target) return;
            const qreal inset = qEnvironmentVariable("HICS_FM_TEST_GALLERY_ANCHOR") == "partial-card" ? -4 : 2;
            viewport->setProperty("contentX", target->x()+target->width()-viewport->width()+inset);
            anchorPositioned = true; barrierStage = -1; return;
        }
        QQuickItem* row = nullptr;
        if (!ready() || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, sourceIndex)) || !row) return;
        if (row->property("renameAnchorUri").toString() != source) { fail("first live row is not frozen raw source"); return; }
        if (mode == "columns" && owner == model) { fail("Columns did not use private active model"); return; }
        capture(".before.png", 10); return;
    }
    if (stage == 10) {
        if (!ready()) return;
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, sourceIndex));
        if (!click(row)) { fail("selected row unavailable"); return; }
        stage = 11; return;
    }
    if (stage == 11) {
        if (!ready()) return;
        if (adversarialAnchor && !selectedAnchorPositioned) {
            // choose()->syncPreview() uses Contain and may normalize a clipped
            // card. Establish the adversarial geometry after that real selection.
            QQuickItem* target = nullptr;
            QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,target),Q_ARG(int,sourceIndex));
            if (!target) { fail("selected adversarial source card unavailable"); return; }
            const qreal inset = qEnvironmentVariable("HICS_FM_TEST_GALLERY_ANCHOR") == "partial-card" ? -4 : 2;
            viewport->setProperty("contentX", target->x()+target->width()-viewport->width()+inset);
            selectedAnchorPositioned = true; barrierStage = -1; return;
        }
        capture(".selected.png", 12); return;
    }
    if (stage == 12) {
        if (!ready()) return;
        QString selected;
        if (!QMetaObject::invokeMethod(owner,"selectedSourcesJson",Q_RETURN_ARG(QString,selected))) {
            fail("initial source selection snapshot unavailable"); return;
        }
        const auto selection = QJsonDocument::fromJson(selected.toUtf8()).array();
        if (selection.size() != 1 || selection[0].toObject().value("uri").toString() != source
            || !selection[0].toObject().value("identity").isObject()) {
            fail("initial source selection lacks exact raw URI and local identity"); return;
        }
        if (adversarialAnchor) {
            QVariant value;
            QMetaObject::invokeMethod(view,"renameNameSlot",Q_RETURN_ARG(QVariant,value),Q_ARG(QVariant,QVariant(source)));
            auto* slot = qobject_cast<QQuickItem*>(objectValue(value));
            QQuickItem* row = nullptr;
            QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,sourceIndex));
            auto* label = row ? row->findChild<QQuickItem*>("cutVisualName") : nullptr;
            if (!slot || !label || !label->property("baselineOffset").isValid()) { fail("adversarial pre-F2 slot/baseline unavailable"); return; }
            beforeNameSlot = slot->mapRectToScene(QRectF(0,0,slot->width(),slot->height()));
            beforeNameBaseline = label->mapToScene(QPointF(0,label->property("baselineOffset").toReal())).y();
            auto clip = viewport->mapRectToScene(QRectF(0,0,viewport->width(),viewport->height()));
            for (auto* parent = viewport->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) clip = clip.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            clip = clip.intersected(QRectF(0,0,window->width(),window->height()));
            const auto card = row->mapRectToScene(QRectF(0,0,row->width(),row->height()));
            const bool partial = qEnvironmentVariable("HICS_FM_TEST_GALLERY_ANCHOR") == "partial-card";
            qWarning() << "Gallery adversarial pre-F2" << "card" << card << "slot" << beforeNameSlot << "baseline" << beforeNameBaseline << "clip" << clip;
            if (!clip.contains(beforeNameSlot) || qAbs(card.right()-clip.right()-(partial ? 4 : -2)) > 1
                || viewport->property("contentX").toReal() <= 0) { fail("adversarial right-edge/partial-card geometry not established"); return; }
        }
        savedOwner = owner; savedIdentity = selection[0].toObject().value("identity");
        stage = qEnvironmentVariable("HICS_FM_TEST_RENAME_START") == "menu" ? 13 : 2;
        if (stage == 2) key(Qt::Key_F2);
        else {
            QQuickItem* row = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, sourceIndex));
            if (!row) { fail("menu source row missing"); return; }
            const auto point = row->mapToScene(QPointF(row->width()/2,row->height()/2));
            pointerTime += 1000;
            for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                QMouseEvent event(type,point,window->mapToGlobal(point),type == QEvent::MouseMove ? Qt::NoButton : Qt::RightButton,
                    type == QEvent::MouseButtonPress ? Qt::RightButton : Qt::NoButton,Qt::NoModifier);
                event.setTimestamp(pointerTime++);
                QCoreApplication::sendEvent(window,&event);
            }
        }
        return;
    }
    if (stage == 13) {
        auto* menu = root->findChild<QObject*>("fileContextMenu");
        if (!menu) { fail("file context menu unavailable"); return; }
        // Preserve the first-frame pointer path; diagnostics distinguish an
        // animated hit miss from a later editor focus handoff failure.
        if (!ready()) return;
        auto* action = root->findChild<QQuickItem*>("entryRenameAction");
        if (!action || !action->isVisible()) return;
        const auto clickPoint = action->mapToScene(QPointF(action->width()/2,action->height()/2));
        auto* hit = window->contentItem();
        while (auto* child = hit->childAt(hit->mapFromScene(clickPoint).x(),hit->mapFromScene(clickPoint).y())) hit = child;
        qWarning() << "rename-projections first-frame menu click" << "opened" << menu->property("opened")
            << "opacity" << menu->property("opacity") << "scale" << menu->property("scale")
            << "actionFrame" << action->mapRectToScene(QRectF(0,0,action->width(),action->height()))
            << "visible" << menu->property("visible") << "clickPoint" << clickPoint
            << "deepestHit" << hit << hit->objectName() << hit->metaObject()->className()
            << "enabled" << action->isEnabled() << "editingBefore" << view->property("newFolderEditing");
        if (!click(action)) { fail("actual menu rename click failed"); return; }
        if (menu->property("opened").toBool() && !view->property("renamingEntry").toBool())
            window->grabWindow().save(m_output + ".menu-input.png");
        qWarning() << "rename-projections menu click dispatched" << "editingAfter" << view->property("newFolderEditing")
            << "renaming" << view->property("renamingEntry") << "targetUri" << view->property("renameTargetUri")
            << "menuOpened" << menu->property("opened") << "menuVisible" << menu->property("visible");
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_FOCUS_SUPERSESSION") == 1) {
            auto* filterInput = root->findChild<QQuickItem*>("filterNeedle");
            auto* initialField = view->findChild<QQuickItem*>("newFolderName");
            if (!filterInput || !initialField || !view->property("newFolderEditing").toBool()) {
                fail("supersession requires actual menu rename and real filter field"); return;
            }
            supersessionField = initialField; supersessionDraft = initialField->property("text").toString();
            auto frame = filterInput->mapRectToScene(QRectF(0,0,filterInput->width(),filterInput->height()))
                .intersected(QRectF(0,0,window->width(),window->height()));
            for (auto* parent = filterInput->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) frame = frame.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            if (frame.isEmpty() || !filterInput->isEnabled()) { fail("filter field has no actual click area"); return; }
            const auto point = frame.center();
            // Same dispatch turn as menu activation: precedes deferred focus work.
            for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                QMouseEvent event(type,point,point,type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                    type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&event);
            }
            if (!filterInput->hasActiveFocus()) { fail("real filter-field click did not take focus"); return; }
            stage = 14; return;
        }
        stage = 2; return;
    }
    if (stage == 2) {
        if (field && !focusTrace) {
            struct RenameFocusTrace final : QObject {
                QPointer<QQuickItem> field;
                QPointer<QObject> root;
                QPointer<QQuickWindow> window;
                int events = 0;
                RenameFocusTrace(QObject* parent, QQuickItem* input, QObject* sceneRoot, QQuickWindow* sceneWindow)
                    : QObject(parent), field(input), root(sceneRoot), window(sceneWindow) {
                    field->installEventFilter(this);
                    QObject::connect(sceneWindow,&QQuickWindow::activeFocusItemChanged,this,[this] { dump("activeFocusItemChanged",-1); });
                    dump("installed",-1);
                }
                void dump(const char* event, int reason) {
                    if (++events > 32 || !field || !root || !window) return;
                    auto* menu = root->findChild<QObject*>("fileContextMenu");
                    qWarning() << "rename-projections field focus trace" << events << event << "focusReason" << reason
                        << "cursor" << field->property("cursorPosition") << "selection" << field->property("selectionStart")
                        << field->property("selectionEnd") << "fieldActiveFocus" << field->hasActiveFocus()
                        << "activeFocusItem" << window->activeFocusItem()
                        << "menuOpened" << (menu ? menu->property("opened") : QVariant())
                        << "menuVisible" << (menu ? menu->property("visible") : QVariant());
                }
                bool eventFilter(QObject* watched, QEvent* event) override {
                    if (watched == field && (event->type() == QEvent::FocusIn || event->type() == QEvent::FocusOut))
                        dump(event->type() == QEvent::FocusIn ? "FocusIn" : "FocusOut",static_cast<QFocusEvent*>(event)->reason());
                    return QObject::eventFilter(watched,event);
                }
            };
            focusTrace = new RenameFocusTrace(this,field,root,window);
        }
        if (!ready() || !field || !field->hasActiveFocus() || !view->property("newFolderEditing").toBool()) return;
        // Initial focus readiness admits typing; geometry is asserted only after
        // the resulting draft has polished and passed the stage20 frame barrier.
        if (!editor || editor->property("targetUri").toString() != source
            || objectValue(view->property("entryEditOwner")) != owner) {
            fail("initial editor target/owner mismatch"); return;
        }
        QInputMethodEvent composition(QStringLiteral("候"), {});
        QCoreApplication::sendEvent(field, &composition);
        key(Qt::Key_Return);
        if (owner->property("creatingDirectory").toBool() || !view->property("newFolderEditing").toBool()) {
            fail("IME Enter submitted rename"); return;
        }
        QInputMethodEvent clearComposition;
        QCoreApplication::sendEvent(field, &clearComposition);
        savedField = field; initialY = viewport->property(axis).toReal();
        key(Qt::Key_A, Qt::ControlModifier);
        for (const auto ch : typed) key(0, Qt::NoModifier, QString(ch));
        for (int i = 0; i < 3; ++i) key(Qt::Key_Left, Qt::ShiftModifier);
        savedCursor = field->property("cursorPosition").toInt();
        savedSelectionStart = field->property("selectionStart").toInt();
        savedSelectionEnd = field->property("selectionEnd").toInt();
        if (savedSelectionEnd - savedSelectionStart != 3) { fail("physical draft selection failed"); return; }
        stage = 20; return;
    }
    if (stage == 20) {
        // Capture a settled editor, not the fading menu that launched it.
        // Earlier input/focus checks above keep their original overlap timing.
        if (view->property("contextMenuShowing").toBool()) { barrierStage = -1; return; }
        if (!ready()) return;
        if (!stable()) { fail("settled editor lost draft before capture"); return; }
        QVariant slotValue;
        if (!QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, slotValue), Q_ARG(QVariant, QVariant(source)))) {
            fail("settled live name slot lookup unavailable"); return;
        }
        auto* slotObject = slotValue.value<QObject*>();
        if (!slotObject && slotValue.canConvert<QJSValue>()) slotObject = slotValue.value<QJSValue>().toQObject();
        auto* slot = qobject_cast<QQuickItem*>(slotObject);
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, sourceIndex));
        if (!slot || !row) { fail("settled real name slot/row unavailable"); return; }
        const auto fieldRect = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
        const auto slotRect = slot->mapRectToScene(QRectF(0, 0, slot->width(), slot->height()));
        const auto rowRect = row->mapRectToScene(row->boundingRect());
        auto viewportRect = viewport->mapRectToScene(QRectF(0, 0, viewport->width(), viewport->height()))
            .intersected(QRectF(0, 0, window->width(), window->height()));
        if (adversarialAnchor)
            for (auto* parent = viewport->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) viewportRect = viewportRect.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
        const auto minimumCenter = viewportRect.top() + fieldRect.height() / 2;
        const auto maximumCenter = viewportRect.bottom() - fieldRect.height() / 2;
        if (minimumCenter > maximumCenter) { fail("field taller than real viewport"); return; }
        const auto expectedCenter = qBound(minimumCenter, slotRect.center().y(), maximumCenter);
        const bool clamped = expectedCenter != slotRect.center().y();
        // QQuickTextInput::boundingRect() describes text ink, not the control's
        // frame. Placement compares the actual TextField dimensions to the slot.
        qWarning() << "rename-projections settled text ink/frame" << "ink"
            << field->mapRectToScene(field->boundingRect()) << "controlFrame" << fieldRect;
        auto* nameLabel = row->findChild<QQuickItem*>("cutVisualName");
        if (nameLabel && field->property("baselineOffset").isValid() && nameLabel->property("baselineOffset").isValid()) {
            qWarning() << "rename-projections settled baseline diagnostic" << "fieldBaselineSceneY"
                << field->mapToScene(QPointF(0, field->property("baselineOffset").toReal())).y()
                << "nameBaselineSceneY"
                << nameLabel->mapToScene(QPointF(0, nameLabel->property("baselineOffset").toReal())).y();
        }
        qWarning() << "rename-projections settled geometry" << "field" << fieldRect << "nameSlot" << slotRect
            << "row" << rowRect << "viewport" << viewportRect << "expectedFieldCenterY" << expectedCenter
            << "viewportClamped" << clamped;
        if (!editor->property("anchored").toBool()
            || fieldRect.left() < slotRect.left() - 1 || fieldRect.right() > slotRect.right() + 1) {
            fail("settled field escapes actual live name-slot width or is unanchored"); return;
        }
        if (qAbs(fieldRect.center().y() - expectedCenter) > 1) {
            qWarning() << "rename-projections failed settled editor" << "localRect"
                << QRectF(editor->x(), editor->y(), editor->width(), editor->height())
                << "sceneRect" << editor->mapRectToScene(editor->boundingRect())
                << "fieldCenter" << editor->property("fieldCenter")
                << "targetRect" << editor->property("targetRect")
                << "viewSceneRect" << view->mapRectToScene(view->boundingRect())
                << "viewHeight" << view->height()
                << "actualSlotInView" << slot->mapRectToItem(view, QRectF(0, 0, slot->width(), slot->height()));
            for (auto* item = field; item; item = item->parentItem()) {
                qWarning() << "rename-projections failed field ancestor" << item->objectName()
                    << item->metaObject()->className() << "localRect"
                    << QRectF(item->x(), item->y(), item->width(), item->height())
                    << "sceneRect" << item->mapRectToScene(item->boundingRect());
                if (item == view) break;
            }
            fail("settled field center does not align with real name slot within viewport"); return;
        }
        for (const auto* name : {"createFolderConfirm", "createFolderCancel"}) {
            auto* action = view->findChild<QQuickItem*>(name);
            if (!action || !action->isVisible() || !action->isEnabled()) { fail("rename action missing"); return; }
            const auto actionFrame = action->mapRectToScene(QRectF(0,0,action->width(),action->height()));
            auto available = view->mapRectToScene(QRectF(0,0,view->width(),view->height()))
                .intersected(QRectF(0,0,window->width(),window->height()));
            for (auto* parent = action->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip()) available = available.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
            if (!available.contains(actionFrame) || actionFrame.intersects(fieldRect)) {
                qWarning() << "projection action geometry" << name << actionFrame << "available" << available << "field" << fieldRect;
                fail("rename action clipped or overlapping field"); return;
            }
        }
        if (!centeredActions() || !readableSupport()) return;
        if (mode == "gallery") {
            auto* label = editor->findChild<QQuickItem*>("renameFieldPurpose");
            if (!label || !label->isVisible() || label->property("lineCount").toInt() != 1
                || label->property("truncated").toBool()) {
                fail("Gallery filename label must remain visible on one untruncated line"); return;
            }
            const auto labelFrame = label->mapRectToScene(QRectF(0, 0, label->width(), label->height()));
            const auto textLeft = fieldRect.left() + field->property("leftPadding").toReal();
            if (qAbs(labelFrame.left() + label->property("leftPadding").toReal() - textLeft) > 1
                || labelFrame.right() - label->property("rightPadding").toReal()
                    > fieldRect.right() - field->property("rightPadding").toReal() + 1) {
                fail("Gallery filename label does not align/fit the actual input text area"); return;
            }
        }
        if (adversarialAnchor) {
            const auto baseline = field->mapToScene(QPointF(0,field->property("baselineOffset").toReal())).y();
            qWarning() << "Gallery adversarial baseline" << "before" << beforeNameBaseline << "field" << baseline;
            if (qAbs(slotRect.left()-beforeNameSlot.left()) > 1 || qAbs(slotRect.top()-beforeNameSlot.top()) > 1
                || qAbs(fieldRect.center().y()-beforeNameSlot.center().y()) > 1
                || qAbs(baseline-beforeNameBaseline) > 2) { fail("adversarial field moved from pre-F2 name slot/baseline"); return; }
            std::fprintf(stderr,"PASS: Gallery adversarial nonfirst anchor geometry before F2 and settled draft\n");
        }
        capture(".editor.png", 21); return;
    }
    if (stage == 21) {
        if (!ready()) return;
        if (!stable()) { fail("editor changed between settled capture and controlled focus seam"); return; }
        if (mode == "gallery" && qEnvironmentVariableIntValue("HICS_FM_TEST_SKIP_GALLERY_FOCUS_SEAM") != 1) {
            auto* gallery = view->findChild<QQuickItem*>("galleryView");
            const auto cursor = gallery ? gallery->property("currentUri").toString() : QString();
            QString selection;
            QMetaObject::invokeMethod(owner,"selectedSourcesJson",Q_RETURN_ARG(QString,selection));
            if (!gallery) { fail("Gallery focus guard unavailable"); return; }
            // Deliberate focus seam: no activation key and no launch of an external app.
            qWarning() << "rename-projections Gallery controlled focus before"
                << "interactionEnabled" << gallery->property("interactionEnabled")
                << "cursorUri" << cursor << "sources" << selection << "owner" << owner
                << "entryEditOwner" << objectValue(view->property("entryEditOwner"))
                << "savedField" << savedField.data() << "field" << field
                << "text" << field->property("text") << "cursor" << field->property("cursorPosition")
                << "selection" << field->property("selectionStart") << field->property("selectionEnd")
                << "savedCursorSelection" << savedCursor << savedSelectionStart << savedSelectionEnd;
            gallery->forceActiveFocus(); key(Qt::Key_Right);
            QString after;
            QMetaObject::invokeMethod(owner,"selectedSourcesJson",Q_RETURN_ARG(QString,after));
            auto* focused = window->activeFocusItem();
            qWarning() << "rename-projections Gallery controlled focus after Right"
                << "interactionEnabled" << gallery->property("interactionEnabled")
                << "cursorUri" << gallery->property("currentUri") << "sources" << after << "owner" << owner
                << "entryEditOwner" << objectValue(view->property("entryEditOwner"))
                << "savedField" << savedField.data() << "field" << field
                << "text" << field->property("text") << "cursor" << field->property("cursorPosition")
                << "selection" << field->property("selectionStart") << field->property("selectionEnd")
                << "savedCursorSelection" << savedCursor << savedSelectionStart << savedSelectionEnd
                << "editing" << view->property("newFolderEditing") << "targetUri" << editor->property("targetUri")
                << "focus" << focused << (focused ? focused->objectName() : QString())
                << (focused ? focused->metaObject()->className() : "none") << "stable" << stable();
            // The deliberately forced focus loss follows native TextField
            // deselection semantics. The command guard protects file state and
            // the draft, rather than a focused field's selection highlight.
            if (selection != after || cursor != gallery->property("currentUri").toString()
                || !savedField || savedField != field || field->property("text").toString() != typed
                || !view->property("newFolderEditing").toBool()
                || editor->property("targetUri").toString() != source
                || objectValue(view->property("entryEditOwner")) != savedOwner || owner != savedOwner) {
                fail("controlled Gallery focus/Right changed frozen editor target, draft or file selection"); return;
            }
            field->forceActiveFocus();
            // Re-establish the selection through real user input after returning
            // focus. All subsequent wheel/refresh checks retain strict stable().
            key(Qt::Key_End);
            for (int index = 0; index < 3; ++index) key(Qt::Key_Left,Qt::ShiftModifier);
            savedCursor = field->property("cursorPosition").toInt();
            savedSelectionStart = field->property("selectionStart").toInt();
            savedSelectionEnd = field->property("selectionEnd").toInt();
            if (!field->hasActiveFocus() || savedSelectionEnd-savedSelectionStart != 3 || !stable()) {
                fail("real post-focus selection baseline could not be established"); return;
            }
            std::fprintf(stderr,"PASS: Gallery controlled focus/Right protects file state and draft; native focus deselection followed by real End/ShiftLeft baseline\n");
        }
        if (mode == "gallery" && qEnvironmentVariableIntValue("HICS_FM_TEST_SKIP_GALLERY_FOCUS_SEAM") == 1)
            std::fprintf(stderr,"PASS: Gallery path omits controlled focus seam; strict draft stability remains active\n");
        stage = 3; return;
    }
    if (stage == 3) {
        if (!ready() || viewport->property("moving").toBool()) return;
        if (!stable()) {
            auto* menu = root->findChild<QObject*>("fileContextMenu");
            qWarning() << "rename-projections scroll stable failure" << "field" << field << "savedField" << savedField.data()
                << "text" << (field ? field->property("text") : QVariant()) << "expectedText" << typed
                << "cursor" << (field ? field->property("cursorPosition") : QVariant()) << "expectedCursor" << savedCursor
                << "selection" << (field ? field->property("selectionStart") : QVariant())
                << (field ? field->property("selectionEnd") : QVariant()) << "expectedSelection" << savedSelectionStart << savedSelectionEnd
                << "targetUri" << (editor ? editor->property("targetUri") : QVariant()) << "expectedUri" << source
                << "owner" << owner << "savedOwner" << savedOwner.data() << "entryEditOwner" << view->property("entryEditOwner")
                << "editing" << view->property("newFolderEditing") << "fieldFocus" << (field && field->hasActiveFocus())
                << "activeFocus" << window->activeFocusItem()
                << "menuOpened" << (menu ? menu->property("opened") : QVariant())
                << "menuVisible" << (menu ? menu->property("visible") : QVariant())
                << "menuOpacity" << (menu ? menu->property("opacity") : QVariant())
                << "menuScale" << (menu ? menu->property("scale") : QVariant());
            if (menu) {
                for (auto* child : menu->findChildren<QObject*>()) {
                    const auto type = QString::fromLatin1(child->metaObject()->className());
                    if (!type.contains("Transition") && !type.contains("Animation")) continue;
                    qWarning() << "rename-projections menu motion diagnostic" << child->objectName() << type
                        << "running" << child->property("running") << "enabled" << child->property("enabled");
                }
            }
            fail("scroll lost persistent editor/draft/identity"); return;
        }
        const auto y = viewport->property(axis).toReal();
        if (y - initialY < extent * 3) {
            if (wheels > 50) { fail("physical wheel did not move viewport three screens"); return; }
            wheel(-1); return;
        }
        QVariant hiddenSlot;
        QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, hiddenSlot), Q_ARG(QVariant, QVariant(source)));
        auto* retainedSlot = qobject_cast<QQuickItem*>(objectValue(hiddenSlot));
        if (retainedSlot && retainedSlot->mapRectToScene(QRectF(0,0,retainedSlot->width(),retainedSlot->height()))
            .intersects(viewport->mapRectToScene(QRectF(0,0,viewport->width(),viewport->height())))) {
            fail("source name still intersects viewport after physical wheel"); return;
        }
        if (editor->property("anchored").toBool()) { fail("offscreen editor did not enter fallback"); return; }
        std::fprintf(stderr, "PASS: physical wheel hides source while same editor retains draft\n");
        stage = 30; return;
    }
    if (stage == 30) {
        if (!ready() || viewport->property("moving").toBool()) return;
        if (!stable()) { fail("hidden editor lost draft before capture"); return; }
        const auto preferredWidth = editor->property("preferredRenameWidth");
        if (!preferredWidth.isValid() || preferredWidth.toReal() <= 0
            || editor->width() > qMin(view->width(), preferredWidth.toReal()) + 1) {
            qWarning() << "rename-projections hidden fallback width" << "actual" << editor->width()
                << "preferred" << preferredWidth << "viewWidth" << view->width();
            fail("hidden rename fallback expands beyond preferred width"); return;
        }
        capture(".hidden.png", 31); return;
    }
    if (stage == 31) {
        if (!ready()) return;
        stage = 4;
        // Controlled read refresh, not a natural watcher race or F5 input.
        if (!QMetaObject::invokeMethod(owner, "refresh")) fail("controlled refresh unavailable");
        return;
    }
    if (stage == 4) {
        if (!ready()) return;
        if (!stable()) { fail("controlled refresh replaced editor or draft"); return; }
        stage = 5; wheels = 0; return;
    }
    if (stage == 5) {
        if (!ready() || viewport->property("moving").toBool()) return;
        if (!stable()) { fail("return scroll replaced editor or draft"); return; }
        if (adversarialAnchor) {
            // Refresh may already reveal this nonfirst card. Still require an
            // actual return gesture, then stop on real anchoring rather than
            // overshooting to zero as the default first-card scenario can do.
            if (wheels == 0 || !editor->property("anchored").toBool()) {
                if (wheels > 80) { fail("adversarial physical return wheel failed to reveal source"); return; }
                wheel(viewport->property(axis).toReal() > initialY ? 1 : -1); return;
            }
            std::fprintf(stderr,"PASS: Gallery nonfirst physical return wheel restores actual source anchoring\n");
        } else if (viewport->property(axis).toReal() > initialY + 2) {
            if (wheels > 80) { fail("physical return wheel failed"); return; }
            wheel(1); return;
        }
        if (!editor->property("anchored").toBool()) return;
        if (!field->hasActiveFocus()) { fail("scroll stole text focus"); return; }
        stage = scenario == "conflict" ? 60 : 6;
        if (scenario == "cancel") { key(Qt::Key_Escape); return; }
        if (qEnvironmentVariable("HICS_FM_TEST_RENAME_ROUTE") == "mouse") {
            auto* confirm = view->findChild<QQuickItem*>("createFolderConfirm");
            if (!confirm || !confirm->isVisible() || !confirm->isEnabled()) {
                fail("Tree rename mouse confirm unavailable"); return;
            }
            const auto buttonRect = confirm->mapRectToScene(QRectF(0, 0, confirm->width(), confirm->height()));
            const auto center = buttonRect.center();
            auto available = QRectF(0, 0, window->width(), window->height());
            for (auto* parent = confirm->parentItem(); parent; parent = parent->parentItem()) {
                if (!parent->isVisible() || !parent->isEnabled()) { fail("Tree confirm has inactive ancestor"); return; }
                if (parent->clip()) available = available.intersected(
                    parent->mapRectToScene(QRectF(0, 0, parent->width(), parent->height())));
            }
            qWarning() << "rename-projections Tree mouse confirm" << "buttonFrame" << buttonRect
                << "center" << center << "availableClip" << available;
            if (buttonRect.isEmpty() || !available.contains(center)) {
                fail("Tree confirm center outside real window/ancestor clip"); return;
            }
            // The shared click helper dispatches real move/press/release events.
            if (!click(confirm)) fail("Tree rename physical confirm click failed");
        } else key(Qt::Key_Return);
        return;
    }
    if (stage == 60) {
        if (!ready() || owner->property("creatingDirectory").toBool()) return;
        if (!stable() || owner->property("creationError").toString().isEmpty()) {
            qWarning() << "rename-projections conflict state" << "error" << owner->property("creationError")
                << "stable" << stable() << "owner" << owner << "savedOwner" << savedOwner.data()
                << "entryEditOwner" << objectValue(view->property("entryEditOwner"))
                << "field" << field << "savedField" << savedField.data()
                << "text" << (field ? field->property("text") : QVariant()) << "expectedText" << typed
                << "cursor" << (field ? field->property("cursorPosition") : QVariant()) << "expectedCursor" << savedCursor
                << "selectionStart" << (field ? field->property("selectionStart") : QVariant()) << "expectedStart" << savedSelectionStart
                << "selectionEnd" << (field ? field->property("selectionEnd") : QVariant()) << "expectedEnd" << savedSelectionEnd
                << "editing" << view->property("newFolderEditing") << "targetUri" << (editor ? editor->property("targetUri") : QVariant())
                << "enabled" << (field ? field->isEnabled() : false)
                << "readOnly" << (field ? field->property("readOnly") : QVariant()) << "focus" << window->activeFocusItem();
            auto describeSubmission = [&](const char* label, const QVariant& value) {
                const auto js = value.value<QJSValue>();
                qWarning() << label << "rawVariant" << value
                    << "json" << QJsonDocument::fromVariant(js.isUndefined() ? value : js.toVariant()).toJson(QJsonDocument::Compact)
                    << "owner" << (js.isObject() ? js.property("owner").toQObject() : nullptr);
            };
            if (editor) {
                describeSubmission("rename-projections editor submittedSelection",editor->property("submittedSelection"));
                for (auto* child : editor->findChildren<QObject*>()) {
                    if (!QString::fromLatin1(child->metaObject()->className()).contains("Timer")) continue;
                    qWarning() << "rename-projections error focus timer" << child->objectName() << child->metaObject()->className()
                        << "running" << child->property("running") << "interval" << child->property("interval");
                    describeSubmission("rename-projections timer submission",child->property("submission"));
                }
            }
            fail("conflict lost draft or lacks error"); return;
        }
        if (!centeredActions() || !readableSupport()) return;
        capture(".error.png",61); return;
    }
    if (stage == 61) {
        if (!ready()) return;
        if (!field || !field->isEnabled() || !field->hasActiveFocus() || field != savedField
            || owner != savedOwner || objectValue(view->property("entryEditOwner")) != savedOwner
            || editor->property("targetUri").toString() != source || field->property("text").toString() != typed) {
            fail("error editor is not focused/enabled with original field, draft and frozen target"); return;
        }
        key(Qt::Key_End);
        for (int index = 0; index < 3; ++index) key(Qt::Key_Left,Qt::ShiftModifier);
        if (field->property("selectedText").toString() != "txt"
            || field->property("selectionStart").toInt() != typed.size()-3
            || field->property("selectionEnd").toInt() != typed.size()) {
            fail("real error-editor End/ShiftLeft did not select txt suffix"); return;
        }
        for (const auto character : QStringLiteral("log")) key(0,Qt::NoModifier,QString(character));
        stage = 62; return;
    }
    if (stage == 62) {
        if (!ready()) return;
        const auto edited = typed.left(typed.size()-3)+QStringLiteral("log");
        if (!field || field != savedField || owner != savedOwner
            || objectValue(view->property("entryEditOwner")) != savedOwner
            || !view->property("newFolderEditing").toBool() || editor->property("targetUri").toString() != source
            || owner->property("creatingDirectory").toBool() || field->property("text").toString() != edited
            || field->property("cursorPosition").toInt() != edited.size()
            || field->property("selectionStart").toInt() != edited.size()
            || field->property("selectionEnd").toInt() != edited.size()) {
            fail("real error-editor replacement did not edit draft while retaining frozen target"); return;
        }
        std::fprintf(stderr,"PASS: conflict editor real End/ShiftLeft/text edits draft before Escape without retry submission\n");
        key(Qt::Key_Escape); stage = 6; return;
    }
    if (stage == 6) {
        if (!ready() || owner->property("creatingDirectory").toBool() || view->property("newFolderEditing").toBool()) return;
        if (scenario == "commit" && !owner->property("creationError").toString().isEmpty()) { fail("submit failed"); return; }
        capture(".result.png", 7); return;
    }
    if (stage == 7) {
        if (!ready()) return;
        const auto expectedUri = scenario == "commit" ? qEnvironmentVariable("HICS_FM_TEST_RENAME_TARGET") : source;
        QString selected;
        QMetaObject::invokeMethod(owner,"selectedSourcesJson",Q_RETURN_ARG(QString,selected));
        const auto selection = QJsonDocument::fromJson(selected.toUtf8()).array();
        if (!savedOwner || savedOwner != owner || selection.size() != 1
            || selection[0].toObject().value("uri").toString() != expectedUri
            || selection[0].toObject().value("identity") != savedIdentity) {
            qWarning() << "rename-projections result selection" << selected << "expectedUri" << expectedUri;
            fail("result owner/selection changed frozen local identity or did not follow rename URI"); return;
        }
        auto* projection = mode == "columns" ? view->findChild<QQuickItem*>("columnsView")
            : mode == "gallery" ? view->findChild<QQuickItem*>("galleryView") : view;
        const int cursor = projection ? projection->property("currentIndex").toInt() : -1;
        QString cursorUri;
        QMetaObject::invokeMethod(owner,"rowUri",Q_RETURN_ARG(QString,cursorUri),Q_ARG(int,cursor));
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,cursor));
        auto visible = row ? row->mapRectToScene(QRectF(0,0,row->width(),row->height())) : QRectF();
        visible = visible.intersected(QRectF(0,0,window->width(),window->height()));
        for (auto* parent = row ? row->parentItem() : nullptr; parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
        if (!projection || cursorUri != expectedUri || !row || visible.isEmpty()
            || row->property("renameAnchorUri").toString() != expectedUri || !row->property("isSelected").toBool()
            || (mode != "icons" && projection->property("currentUri").toString() != expectedUri)) {
            qWarning() << "rename-projections result cursor" << cursor << cursorUri << "expected" << expectedUri
                << "row" << row << "visible" << visible;
            fail("result cursor and actual visible selected delegate did not follow target"); return;
        }
        bool focusInside = false, focusInEditor = false;
        for (auto* item = window->activeFocusItem(); item; item = item->parentItem()) {
            if (item == view) focusInside = true;
            if (item == editor || item == field) focusInEditor = true;
        }
        if (!focusInside || focusInEditor) { fail("result focus did not return from hidden editor into FileView"); return; }
        std::fprintf(stderr,"PASS: projection rename result selection/local identity/cursor/visible delegate/focus\n");
        stage = -1;
        std::fprintf(stderr, "PASS: persistent projection rename view=%s real F2/wheel/refresh/return/%s\n",
            qPrintable(mode), qEnvironmentVariable("HICS_FM_TEST_RENAME_ROUTE") == "mouse" ? "mouse-confirm" : "Enter");
        QCoreApplication::exit(0); return;
    }
    return;
}
