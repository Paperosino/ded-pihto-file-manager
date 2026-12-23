// Actual F2 + wheel input; the Python driver verifies the complete disk namespace and journal.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_INLINE_RENAME") == 1) {
    static int stage = 0, barrierStage = -1, wheels = 0;
    static quint64 frame = 0, barrier = 0;
    static bool connected = false, dispatching = false;
    static QElapsedTimer deadline;
    static QPointer<QQuickItem> savedField;
    static qreal initialY = 0, unselectedNameCenterY = 0;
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
        std::fprintf(stderr, "inline-rename stage=%d wheels=%d: %s\n", stage, wheels, why);
        stage = -1; finishSmoke(905);
    };
    if (stage < 0) return;
    if (deadline.elapsed() > 35000) { fail("own deadline"); return; }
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
            if (!saved) { stage = -1; finishSmoke(906); return; }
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
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    const auto mode = qEnvironmentVariable("HICS_FM_TEST_INLINE_RENAME_VIEW");
    auto* viewport = view->findChild<QQuickItem*>(mode == "tree" ? "treeViewport" : "listViewport");
    auto* field = view->findChild<QQuickItem*>("newFolderName");
    auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
    const auto source = qEnvironmentVariable("HICS_FM_TEST_INLINE_RENAME_SOURCE");
    const auto typed = qEnvironmentVariable("HICS_FM_TEST_INLINE_RENAME_TYPED");
    auto stable = [&] {
        return savedField && savedField == field && view->property("newFolderEditing").toBool()
            && field->property("text").toString() == typed
            && field->property("cursorPosition").toInt() == savedCursor
            && field->property("selectionStart").toInt() == savedSelectionStart
            && field->property("selectionEnd").toInt() == savedSelectionEnd && editor
            && editor->property("targetUri").toString() == source;
    };
    auto wheel = [&](int direction) {
        const auto point = viewport->mapToScene(QPointF(viewport->width() * .8, viewport->height() * .7));
        // A real wheel gesture follows pointer entry. The window delivery agent must
        // see the hover target; the previously focused editor is elsewhere.
        static ulong timestamp = 2100000;
        timestamp += 100;
        const auto global = window->mapToGlobal(point);
        QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(timestamp);
        QCoreApplication::sendEvent(window, &hover);
        QWheelEvent event(point, global, QPoint(), QPoint(0, direction * 1200), Qt::NoButton,
            Qt::NoModifier, Qt::NoScrollPhase, false);
        event.setTimestamp(timestamp + 1);
        event.setAccepted(false);
        const auto beforeY = viewport->property("contentY").toReal();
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
            qWarning() << "inline-rename wheel diagnostic" << "stage" << stage << "wheel" << wheels
                << "point" << point << "global" << global << "sendEvent" << delivered << "accepted" << event.isAccepted()
                << "beforeY" << beforeY << "afterY" << viewport->property("contentY") << "initialY" << initialY
                << "height" << viewport->height() << "contentHeight" << viewport->property("contentHeight")
                << "interactive" << viewport->property("interactive") << "enabled" << viewport->isEnabled()
                << "visible" << viewport->isVisible() << "moving" << viewport->property("moving")
                << "hit" << hit->objectName() << hit->metaObject()->className() << "ancestors" << ancestors;
        }
    };
    if (stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../inline-rename-fixture")) { fail("not owned fixture"); return; }
        auto* initial = view->findChild<QQuickItem*>("listViewport");
        QQuickItem* row = nullptr;
        if (!initial || !QMetaObject::invokeMethod(initial, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0)) || !row || !ready()) return;
        stage = 1;
        if (mode == "tree") {
            if (!click(row)) { fail("initial row unavailable"); return; }
            key(Qt::Key_4, Qt::ControlModifier);
        }
        return;
    }
    if (!viewport) return;
    // QPointer distinguishes reuse of a live instance from allocator address reuse.
    static QList<QPair<QPointer<QQuickItem>, int>> original;
    static bool rebound = false;
    auto checkRows = [&](bool remember, bool requireFirst) {
        bool sawFirst = false;
        for (int i = 0; i < 320; ++i) {
            QQuickItem* item = nullptr;
            if (!QMetaObject::invokeMethod(viewport, "itemAtIndex",
                    Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, i))) return false;
            if (!item) continue;
            const auto name = QStringLiteral("entry-%1.txt").arg(i, 4, 10, QLatin1Char('0'));
            const auto uri = QUrl::fromLocalFile(QDir::home().filePath(name));
            const auto selected = item->property(mode == "tree" ? "selected" : "isSelected");
            if (QUrl(item->property("renameAnchorUri").toString()) != uri
                || !selected.isValid() || selected.toBool() != (i == 0)
                || (mode == "details" && item->property("name").toString() != QChar(0x2068) + name + QChar(0x2069))) {
                qWarning() << "delegate mismatch" << i << item->property("name") << selected
                           << item->property("renameAnchorUri") << uri;
                return false;
            }
            if (remember) original.append(qMakePair(QPointer<QQuickItem>(item), i));
            else for (const auto& pair : original)
                if (pair.first.data() == item && pair.second != i) rebound = true;
            if (i == 0) sawFirst = true;
        }
        return !requireFirst || sawFirst;
    };
    if (stage == 1) {
        QQuickItem* row = nullptr;
        if (!ready() || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0)) || !row) return;
        auto* label = row->findChild<QQuickItem*>("cutVisualName");
        if (mode == "details" && !label) { fail("real name label unavailable"); return; }
        if (label) unselectedNameCenterY = label->mapRectToScene(label->boundingRect()).center().y();
        capture(".before.png", 10); return;
    }
    if (stage == 10) {
        if (!ready()) return;
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0));
        if (!click(row)) { fail("selected row unavailable"); return; }
        stage = 11; return;
    }
    if (stage == 11) {
        if (!ready()) return;
        if (!checkRows(true, true)) { fail("initial delegate selection or URI"); return; }
        capture(".selected.png", 12); return;
    }
    if (stage == 12) {
        if (!ready()) return;
        if (mode == "details") {
            QQuickItem* row = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0));
            auto* label = row ? row->findChild<QQuickItem*>("cutVisualName") : nullptr;
            auto* size = row ? row->findChild<QQuickItem*>("fileSize") : nullptr;
            if (!label || !size) { fail("real name/metadata labels unavailable"); return; }
            const auto labelRect = label->mapRectToScene(label->boundingRect());
            const auto sizeRect = size->mapRectToScene(size->boundingRect());
            const auto rowRect = row->mapRectToScene(row->boundingRect());
            qWarning() << "inline-rename selected geometry" << "beforeNameY" << unselectedNameCenterY
                << "name" << labelRect << "size" << sizeRect << "row" << rowRect;
            if (qAbs(labelRect.center().y() - unselectedNameCenterY) > 1) { fail("selection moved filename vertically"); return; }
            if (qAbs(labelRect.center().y() - sizeRect.center().y()) > 2
                || qAbs(labelRect.center().y() - rowRect.center().y()) > 2) {
                fail("filename not aligned with metadata/row center"); return;
            }
        }
        stage = 2; key(Qt::Key_F2); return;
    }
    if (stage == 2) {
        if (!ready() || !field || !field->hasActiveFocus() || !view->property("newFolderEditing").toBool()) return;
        QQuickItem* sourceRow = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, sourceRow), Q_ARG(int, 0));
        if (!sourceRow || !field->mapRectToScene(QRectF(0, 0, field->width(), field->height())).intersects(sourceRow->mapRectToScene(sourceRow->boundingRect()))) {
            fail("field outside real selected row"); return;
        }
        QVariant slotValue;
        if (!QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, slotValue), Q_ARG(QVariant, QVariant(source)))) {
            fail("live name slot lookup unavailable"); return;
        }
        auto* slotObject = slotValue.value<QObject*>();
        if (!slotObject && slotValue.canConvert<QJSValue>()) slotObject = slotValue.value<QJSValue>().toQObject();
        auto* slot = qobject_cast<QQuickItem*>(slotObject);
        if (!slot || !field->mapRectToScene(QRectF(0, 0, field->width(), field->height())).intersects(slot->mapRectToScene(slot->boundingRect()))) {
            fail("field outside live selected name slot"); return;
        }
        if (mode == "details") {
            const auto slotRect = slot->mapRectToScene(slot->boundingRect());
            const auto fieldRect = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
            auto* size = sourceRow->findChild<QQuickItem*>("fileSize");
            const auto sizeRect = size ? size->mapRectToScene(size->boundingRect()) : QRectF();
            qWarning() << "inline-rename field geometry" << "field" << fieldRect << "nameSlot" << slotRect << "size" << sizeRect;
            if (fieldRect.left() < slotRect.left() - 1 || fieldRect.right() > slotRect.right() + 1
                || (!sizeRect.isEmpty() && fieldRect.intersects(sizeRect))) {
                fail("rename field escapes name column or covers metadata"); return;
            }
        }
        const auto anchor = editor ? editor->property("targetRect").toRectF() : QRectF();
        if (!editor || !editor->property("anchored").toBool() || anchor.isEmpty()
            || editor->property("targetUri").toString() != source
            || !editor->mapRectToScene(editor->boundingRect()).intersects(view->mapRectToScene(anchor))) { fail("editor not at name anchor"); return; }
        QInputMethodEvent composition(QStringLiteral("候"), {});
        QCoreApplication::sendEvent(field, &composition);
        key(Qt::Key_Return);
        if (model->property("creatingDirectory").toBool() || !view->property("newFolderEditing").toBool()) {
            fail("IME Enter submitted rename"); return;
        }
        QInputMethodEvent clearComposition;
        QCoreApplication::sendEvent(field, &clearComposition);
        savedField = field; initialY = viewport->property("contentY").toReal();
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
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0));
        if (!slot || !row) { fail("settled real name slot/row unavailable"); return; }
        const auto fieldRect = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
        const auto slotRect = slot->mapRectToScene(slot->boundingRect());
        const auto rowRect = row->mapRectToScene(row->boundingRect());
        const auto viewportRect = viewport->mapRectToScene(viewport->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        const auto minimumCenter = viewportRect.top() + fieldRect.height() / 2;
        const auto maximumCenter = viewportRect.bottom() - fieldRect.height() / 2;
        if (minimumCenter > maximumCenter) { fail("field taller than real viewport"); return; }
        const auto expectedCenter = qBound(minimumCenter, slotRect.center().y(), maximumCenter);
        const bool clamped = expectedCenter != slotRect.center().y();
        // QQuickTextInput::boundingRect() describes text ink, not the control's
        // frame. Placement compares the actual TextField dimensions to the slot.
        qWarning() << "inline-rename settled text ink/frame" << "ink"
            << field->mapRectToScene(field->boundingRect()) << "controlFrame" << fieldRect;
        auto* nameLabel = row->findChild<QQuickItem*>("cutVisualName");
        if (nameLabel && field->property("baselineOffset").isValid() && nameLabel->property("baselineOffset").isValid()) {
            qWarning() << "inline-rename settled baseline diagnostic" << "fieldBaselineSceneY"
                << field->mapToScene(QPointF(0, field->property("baselineOffset").toReal())).y()
                << "nameBaselineSceneY"
                << nameLabel->mapToScene(QPointF(0, nameLabel->property("baselineOffset").toReal())).y();
        }
        qWarning() << "inline-rename settled geometry" << "field" << fieldRect << "nameSlot" << slotRect
            << "row" << rowRect << "viewport" << viewportRect << "expectedFieldCenterY" << expectedCenter
            << "viewportClamped" << clamped;
        if (qAbs(fieldRect.center().y() - expectedCenter) > 1) {
            qWarning() << "inline-rename failed settled editor" << "localRect"
                << QRectF(editor->x(), editor->y(), editor->width(), editor->height())
                << "sceneRect" << editor->mapRectToScene(editor->boundingRect())
                << "fieldCenter" << editor->property("fieldCenter")
                << "targetRect" << editor->property("targetRect")
                << "viewSceneRect" << view->mapRectToScene(view->boundingRect())
                << "viewHeight" << view->height()
                << "actualSlotInView" << slot->mapRectToItem(view, slot->boundingRect());
            for (auto* item = field; item; item = item->parentItem()) {
                qWarning() << "inline-rename failed field ancestor" << item->objectName()
                    << item->metaObject()->className() << "localRect"
                    << QRectF(item->x(), item->y(), item->width(), item->height())
                    << "sceneRect" << item->mapRectToScene(item->boundingRect());
                if (item == view) break;
            }
            fail("settled field center does not align with real name slot within viewport"); return;
        }
        capture(".editor.png", 3); return;
    }
    if (stage == 3) {
        if (!ready() || viewport->property("moving").toBool()) return;
        if (!stable()) { fail("scroll lost persistent editor/draft/identity"); return; }
        if (!checkRows(false, false)) { fail("stale delegate after scroll"); return; }
        const auto y = viewport->property("contentY").toReal();
        if (y - initialY < viewport->height() * 3) {
            if (wheels > 50) { fail("physical wheel did not move viewport three screens"); return; }
            wheel(-1); return;
        }
        QQuickItem* oldRow = nullptr;
        QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, oldRow), Q_ARG(int, 0));
        if (oldRow) { if (wheels > 70) { fail("source delegate not recycled"); return; } wheel(-1); return; }
        std::fprintf(stderr, "PASS: physical wheel hides and recycles source row while same editor retains draft\n");
        stage = 30; return;
    }
    if (stage == 30) {
        if (!ready() || viewport->property("moving").toBool()) return;
        if (!stable()) { fail("hidden editor lost draft before capture"); return; }
        const auto preferredWidth = editor->property("preferredRenameWidth");
        if (!preferredWidth.isValid() || preferredWidth.toReal() <= 0
            || editor->width() > qMin(view->width(), preferredWidth.toReal()) + 1) {
            qWarning() << "inline-rename hidden fallback width" << "actual" << editor->width()
                << "preferred" << preferredWidth << "viewWidth" << view->width();
            fail("hidden rename fallback expands beyond preferred width"); return;
        }
        capture(".hidden.png", 31); return;
    }
    if (stage == 31) {
        if (!ready()) return;
        stage = 4;
        // Controlled read refresh, not a natural watcher race or F5 input.
        if (!QMetaObject::invokeMethod(model, "refresh")) fail("controlled refresh unavailable");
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
        if (viewport->property("contentY").toReal() > initialY + 2) {
            if (wheels > 80) { fail("physical return wheel failed"); return; }
            wheel(1); return;
        }
        if (!editor->property("anchored").toBool()) return;
        if (!checkRows(false, true) || !rebound) { fail("delegate reuse or restored selection"); return; }
        std::fprintf(stderr, "PASS: same live delegate rebound and selection restored\n");
        if (!field->hasActiveFocus()) { fail("scroll stole text focus"); return; }
        stage = 6;
        if (mode == "tree") {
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
            qWarning() << "inline-rename Tree mouse confirm" << "buttonFrame" << buttonRect
                << "center" << center << "availableClip" << available;
            if (buttonRect.isEmpty() || !available.contains(center)) {
                fail("Tree confirm center outside real window/ancestor clip"); return;
            }
            // The shared click helper dispatches real move/press/release events.
            if (!click(confirm)) fail("Tree rename physical confirm click failed");
        } else key(Qt::Key_Return);
        return;
    }
    if (stage == 6) {
        if (!ready() || model->property("creatingDirectory").toBool() || view->property("newFolderEditing").toBool()) return;
        if (!model->property("creationError").toString().isEmpty()) { fail("submit failed"); return; }
        capture(".result.png", 7); return;
    }
    if (stage == 7) {
        if (!ready()) return;
        stage = -1;
        std::fprintf(stderr, "PASS: persistent inline rename view=%s real F2/wheel/refresh/return/%s\n",
            qPrintable(mode), mode == "tree" ? "mouse-confirm" : "Enter");
        finishSmoke(0); return;
    }
    return;
}
