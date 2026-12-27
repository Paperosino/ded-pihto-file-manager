// Actual Tree rename input: F2 or a physical context-menu click. The driver owns the independent
// namespace/bytes/inode/journal oracle; no action is invoked directly here.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_RENAME") == 1) {
    static int stage = 0, barrierStage = -1, errorWheels = 0;
    static bool dispatching = false, connected = false, refreshRequested = false;
    static quint64 frame = 0, barrier = 0;
    static QElapsedTimer deadline;
    static QString captured, childReceipt;
    static QPointer<QQuickItem> persistentField;
    if (!deadline.isValid()) deadline.start();
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "tree-rename stage=%d: %s; error=%s\n", stage, why,
            qPrintable(model->property("creationError").toString()));
        stage = -1; finishSmoke(903);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 35000) { fail("own deadline"); return; }
    const bool mouseRename = qEnvironmentVariableIntValue("HICS_FM_TEST_TREE_RENAME_MOUSE") == 1;
    const QString home = QDir::homePath();
    const QString mode = qEnvironmentVariable("HICS_FM_TEST_TREE_RENAME_CASE");
    const QString firstUri = qEnvironmentVariable("HICS_FM_TEST_TREE_RENAME_SOURCE");
    const QString targetUri = qEnvironmentVariable("HICS_FM_TEST_TREE_RENAME_TARGET");
    const bool subtree = mode == "directory-retained";
    const QString typed = qEnvironmentVariable("HICS_FM_TEST_TREE_RENAME_TYPED");
    const auto uri = [&](const QString& path) { return QUrl::fromLocalFile(home + path).toString(QUrl::FullyEncoded); };
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* loader = view ? view->findChild<QObject*>("activeViewLoader") : nullptr;
    auto* projection = loader ? object(loader->property("item")) : nullptr;
    auto* tree = projection && projection->objectName() == "treeViewport" ? projection : nullptr;
    auto* menu = root->findChild<QObject*>("treeContextMenu");
    if (!view) { fail("missing real controls"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    // Switching settles the view model before the visual crossfade finishes.
    // Geometry and captures must observe the live projection after that transition.
    auto* crossfade = view->findChild<QObject*>("viewContentCrossfade");
    if (crossfade && crossfade->property("running").toBool()) return;
    auto readyFrame = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frame; window->update(); return false; }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    auto click = [&](QQuickItem* item, Qt::KeyboardModifiers modifiers = Qt::NoModifier,
                     Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto visible = item->mapRectToScene(item->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center();
        static ulong timestamp = 1800000; timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : button,
                type == QEvent::MouseButtonPress ? button : Qt::NoButton, modifiers);
            event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto metadata = [](QQuickItem* row) {
        const auto value = row ? row->property("modelData") : QVariant();
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toVariant().toMap() : value.toMap();
    };
    auto rowFor = [&](const QString& wanted) -> QQuickItem* {
        if (!tree) return nullptr;
        for (int index = 0; index < tree->property("count").toInt(); ++index) {
            QQuickItem* row = nullptr;
            if (!QMetaObject::invokeMethod(tree, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index))) return nullptr;
            if (row && row->property("index").toInt() == index && metadata(row).value("uri").toString() == wanted) return row;
        }
        return nullptr;
    };
    auto sources = [&] {
        QVariant value;
        if (!QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value))) return QString();
        return value.toString();
    };
    auto capture = [&](const QString& suffix, int nextStage) {
        stage = 90; // No further input until this actual frame has been saved.
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("intermediate capture unavailable"); return; }
        const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix;
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, path, nextStage] {
            const bool saved = m_copyJobGrab->saveToFile(path);
            m_copyJobGrab.clear();
            if (!saved) { stage = -1; finishSmoke(904); return; }
            stage = nextStage;
        });
    };
    if (stage == 0) {
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../tree-rename-fixture")) { fail("not owned fixture"); return; }
        auto* viewport = view->findChild<QObject*>("listViewport");
        QQuickItem* row = nullptr;
        if (!viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0)) || !row || !readyFrame()) return;
        if (menu) { fail("tree menu allocated before entering tree mode"); return; }
        stage = 1; if (!click(row)) { fail("initial row unavailable"); return; }
        key(Qt::Key_4, Qt::ControlModifier); return;
    }
    if (stage == 1 && !tree) return;
    if (!menu) { fail("missing menu after switching to tree"); return; }
    if (stage == 1) {
        if (!tree || !readyFrame()) return;
        auto* row = rowFor(uri("/one"));
        if (!row || metadata(row).value("loading").toBool()) return;
        stage = 2;
        if (!metadata(row).value("expanded").toBool() && !click(row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt()))))) fail("physical twisty unavailable");
        return;
    }
    if (stage == 2) {
        auto* row = rowFor(firstUri);
        if (!row || !readyFrame()) return;
        if ((mode == "directory" || mode == "directory-refresh" || subtree)) {
            stage = 20;
            if (!click(row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt()))))) fail("directory physical twisty unavailable");
            return;
        }
        stage = 3; if (!click(row)) fail("nested row unavailable"); return;
    }
    if (stage == 20) {
        if (!readyFrame()) return;
        auto* row = rowFor(firstUri);
        if (!row || metadata(row).value("loading").toBool()) return;
        if (!metadata(row).value("expanded").toBool() || !rowFor(firstUri + "/dangling")) return;
        if (subtree) {
            stage = 22;
            if (!click(rowFor(firstUri + "/dangling"))) fail("descendant selection unavailable");
            return;
        }
        stage = 3; if (!click(row)) fail("expanded directory selection unavailable"); return;
    }
    if (stage == 22) {
        if (!readyFrame()) return;
        if (view->property("selectionCount").toInt() != 1 || view->property("retainedSelectionCount").toInt() != 1) { fail("initial descendant receipt missing"); return; }
        childReceipt = sources();
        const auto receipts = QJsonDocument::fromJson(childReceipt.toUtf8()).array();
        if (receipts.size() != 1 || receipts[0].toObject().value("uri").toString() != firstUri + "/dangling"
            || !receipts[0].toObject().value("identity").isObject()) { fail("descendant receipt not captured"); return; }
        stage = 23;
        auto* row = rowFor(firstUri);
        if (!row || !click(row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt()))))) fail("descendant collapse unavailable");
        return;
    }
    if (stage == 23) {
        if (!readyFrame()) return;
        if (rowFor(firstUri + "/dangling") || view->property("selectionCount").toInt() != 0
            || view->property("retainedSelectionCount").toInt() != 1) { fail("collapse discarded hidden descendant receipt"); return; }
        // Plain click replaces the whole selection. Ctrl-click is the supported gesture
        // for adding the sole visible rename target while retaining the hidden child.
        stage = 3;
        if (!click(rowFor(firstUri), Qt::ControlModifier)) fail("parent additive selection unavailable");
        return;
    }
    if (stage == 3) {
        auto* row = rowFor(firstUri);
        if (!row || !readyFrame()) return;
        if (!row->property("selected").toBool() || view->property("selectionCount").toInt() != 1) { fail("single nested selection missing"); return; }
        if (subtree && view->property("retainedSelectionCount").toInt() != 2) { fail("parent gesture lost hidden descendant"); return; }
        captured = sources(); stage = mouseRename ? 4 : 6;
        if (mouseRename) { if (!click(row, Qt::NoModifier, Qt::RightButton)) fail("context unavailable"); }
        else key(Qt::Key_F2);
        return;
    }
    if (stage == 4) {
        if (!menu->property("opened").toBool() || !readyFrame()) return;
        if (sources() != captured) { fail("context changed nested selection"); return; }
        capture(".context.png", 5); return;
    }
    if (stage == 5) {
        if (!readyFrame()) return;
        stage = 6; if (!click(root->findChild<QQuickItem*>("treeRenameAction"))) fail("rename menu action unavailable"); return;
    }
    auto* field = root->findChild<QQuickItem*>("newFolderName");
    if (stage == 6) {
        if (menu && menu->property("visible").toBool()) return;
        if (!field || !field->hasActiveFocus() || !view->property("newFolderEditing").toBool() || !readyFrame()) return;
        auto* selectedRow = rowFor(firstUri);
        // Independent physical geometry rejects the old form above the viewport.
        if (!selectedRow || !field->mapRectToScene(QRectF(0, 0, field->width(), field->height())).intersects(
                selectedRow->mapRectToScene(selectedRow->boundingRect()))) {
            fail("rename field is outside selected row"); return;
        }
        QVariant slotValue;
        if (!QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, slotValue), Q_ARG(QVariant, QVariant(firstUri)))) {
            fail("live name slot lookup unavailable"); return;
        }
        auto* slot = qobject_cast<QQuickItem*>(object(slotValue));
        if (!slot || !field->mapRectToScene(QRectF(0, 0, field->width(), field->height())).intersects(slot->mapRectToScene(slot->boundingRect()))) {
            fail("rename field is outside live selected name slot"); return;
        }
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        const auto anchor = editor ? editor->property("targetRect").toRectF() : QRectF();
        if (!editor || !editor->property("anchored").toBool()
            || editor->property("targetUri").toString() != firstUri || anchor.isEmpty()
            || !editor->mapRectToScene(editor->boundingRect()).intersects(view->mapRectToScene(anchor))) {
            fail("rename editor is not anchored at selected name"); return;
        }
        persistentField = field;
        if (!view->property("renamingEntry").toBool()) { fail("editor is not rename editor"); return; }
        if (mode == "bytes" && !model->property("renameEscaped").toBool()) { fail("byte-name editor missing"); return; }
        if (mode == "bytes") {
            auto* hint = root->findChild<QQuickItem*>("byteRenameHint");
            const auto text = hint ? hint->property("text").toString() : QString();
            const auto prefix = qEnvironmentVariable("LANGUAGE").startsWith("ru")
                ? QStringLiteral("Байтовое имя:") : QStringLiteral("Byte name:");
            if (!hint || !hint->isVisible() || !text.startsWith(prefix)
                || !text.contains(QStringLiteral("\\xHH")) || !text.contains(QStringLiteral("\\n"))
                || !text.contains(QStringLiteral("\\\\ —")) || text.contains(QStringLiteral("\\\\xHH"))
                || text.contains(QStringLiteral("\\\\n")) || text.contains(QChar(u'\0'))) {
                qWarning() << "byte hint translation/escape contract" << text;
                fail("byte hint is untranslated, corrupt or overescaped"); return;
            }
        }
        const bool directoryName = mode == "directory" || mode == "directory-refresh" || subtree;
        const QString originalText = mode == "bytes" ? QStringLiteral("bad-\\xFF.txt") : QStringLiteral("a.txt");
        const QString selectedText = directoryName ? originalText
            : mode == "bytes" ? QStringLiteral("bad-\\xFF") : QStringLiteral("a");
        if (field->property("text").toString() != originalText
            || field->property("selectedText").toString() != selectedText) {
            fail("initial basename/directory/escaped-name selection mismatch"); return;
        }
        capture(".editor.png", 7); return;
    }
    if (stage == 7) {
        if (!field || !field->hasActiveFocus() || !readyFrame()) return;
        key(Qt::Key_A, Qt::ControlModifier);
        for (const auto ch : typed) key(0, Qt::NoModifier, QString(ch));
        stage = 8; return;
    }
    if (stage == 8) {
        if (!readyFrame()) return;
        if (!persistentField || persistentField != field || field->property("text").toString() != typed) { fail("physical typing mismatch"); return; }
        if (mode == "directory-refresh" && !refreshRequested) {
            // Controlled read refresh while a typed draft is open; this is not a natural watcher reproduction or F5 input.
            refreshRequested = true;
            stage = 21;
            if (!QMetaObject::invokeMethod(model, "refresh")) fail("controlled read refresh unavailable");
            return;
        }
        if (mode == "swap") {
            // Deliberate controlled substitution after editor snapshot, not a naturally reproduced race.
            const auto source = QUrl(firstUri).toLocalFile();
            if (!QFile::rename(source, home + "/one/original.saved")) { fail("controlled swap could not save source"); return; }
            QFile replacement(source);
            if (!replacement.open(QIODevice::WriteOnly | QIODevice::NewOnly) || replacement.write("replacement") != 11) { fail("controlled swap could not create replacement"); return; }
            replacement.close();
        }
        stage = mode == "escape" ? 11 : 9;
        key(mode == "escape" ? Qt::Key_Escape : Qt::Key_Return); return;
    }
    if (stage == 21) {
        if (!readyFrame()) return;
        QString rows;
        if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, rows))) { fail("refresh Tree projection unavailable"); return; }
        for (const auto entry : QJsonDocument::fromJson(rows.toUtf8()).array()) if (entry.toObject().value("loading").toBool()) return;
        if (!persistentField || persistentField != field || field->property("text").toString() != typed || !view->property("newFolderEditing").toBool()) { fail("controlled refresh lost typed rename draft"); return; }
        if (!rowFor(firstUri + "/dangling")) return;
        std::fprintf(stderr, "PASS: controlled read refresh retained typed Tree rename draft before checked submit\n");
        stage = 8; return;
    }
    if (stage == 9) {
        if (model->property("creatingDirectory").toBool() || !readyFrame()) return;
        if (mode == "conflict" || mode == "swap") {
            if (model->property("creationError").toString().isEmpty()) return;
            if (!view->property("newFolderEditing").toBool() || !field || field->property("text").toString() != typed) { fail("failed rename discarded input"); return; }
            stage = 25; return;
        }
        if (view->property("newFolderEditing").toBool()) return;
        QString rows;
        if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, rows))) { fail("no Tree projection"); return; }
        // A nested refresh publishes a parent before its children. Require both
        // the backend projection and a subsequent rendered frame before testing
        // the physical delegates. A missing child still fails the probe.
        const bool directory = mode == "directory" || mode == "directory-refresh";
        bool expanded = false, child = false;
        for (const auto entry : QJsonDocument::fromJson(rows.toUtf8()).array()) {
            const auto node = entry.toObject();
            if (node.value("loading").toBool()) return;
            const auto path = node.value("uri").toString();
            if (path == targetUri) expanded = node.value("expanded").toBool();
            if (path == targetUri + "/dangling") child = true;
        }
        if (directory) {
            static QElapsedTimer projectionWait;
            static QString projection;
            if (!projectionWait.isValid()) projectionWait.start();
            if (!expanded || !child) {
                if (projectionWait.elapsed() > 5000) fail("renamed branch missing from settled Tree model");
                return;
            }
            if (projection != rows) {
                projection = rows;
                barrier = frame;
                window->update();
                return;
            }
        }
        auto* row = rowFor(targetUri);
        if (!row) return;
        if ((mode == "directory" || mode == "directory-refresh") && (!metadata(row).value("expanded").toBool() || !rowFor(targetUri + "/dangling"))) {
            fail("rename lost expanded directory or remapped visible dangling child"); return;
        }
        if ((mode == "directory" || mode == "directory-refresh")) std::fprintf(stderr, "PASS: Tree rename preserves physical directory expansion and visible dangling child at new URI\n");
        if (subtree) {
            if (metadata(row).value("expanded").toBool() || view->property("selectionCount").toInt() != 1
                || view->property("retainedSelectionCount").toInt() != 2) { fail("rename lost collapsed subtree selection"); return; }
            stage = 24;
            if (!click(row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt()))))) fail("renamed expansion unavailable");
            return;
        }
        QString lead;
        if (!QMetaObject::invokeMethod(model, "treeSelectionLeadUri", Q_RETURN_ARG(QString, lead)) || lead != targetUri) { fail("rename lost Tree selection lead"); return; }
        if (!row->property("selected").toBool() || view->property("selectionCount").toInt() != 1 || view->property("retainedSelectionCount").toInt() != 1 || tree->property("currentUri").toString() != targetUri) { fail("rename lost selection or lead cursor"); return; }
        capture(".result.png", 12); return;
    }
    if (stage == 25) {
        // Observe a frame after the error text changed before checking final layout.
        if (!readyFrame()) return;
        if (!persistentField || persistentField != field || !view->property("newFolderEditing").toBool()
            || field->property("text").toString() != typed) { fail("settled error replaced editor or draft"); return; }
        QVariant slotValue;
        if (!QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, slotValue), Q_ARG(QVariant, QVariant(firstUri)))) {
            fail("error live name slot unavailable"); return;
        }
        auto* slot = qobject_cast<QQuickItem*>(object(slotValue));
        auto* row = rowFor(firstUri);
        if (!slot || !row) { fail("error source row/name slot disappeared"); return; }
        const auto fieldFrame = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
        const auto slotFrame = slot->mapRectToScene(QRectF(0, 0, slot->width(), slot->height()));
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        qWarning() << "tree-rename settled error geometry" << "fieldFrame" << fieldFrame << "nameSlot" << slotFrame
            << "rowFrame" << row->mapRectToScene(QRectF(0, 0, row->width(), row->height()))
            << "editorHeight" << (editor ? editor->height() : -1);
        if (!editor || editor->property("targetUri").toString() != firstUri
            || qAbs(fieldFrame.center().y() - slotFrame.center().y()) > 1) {
            fail("inline error moved field away from frozen source name"); return;
        }
        auto* support = editor->findChild<QQuickItem*>("renameSupportScroll");
        if (!support || !support->isVisible() || !support->isEnabled()) {
            fail("inline error support scroll unavailable"); return;
        }
        const auto supportFrame = support->mapRectToScene(QRectF(0, 0, support->width(), support->height()));
        const auto viewFrame = view->mapRectToScene(QRectF(0, 0, view->width(), view->height()));
        qWarning() << "tree-rename settled error support" << "supportFrame" << supportFrame
            << "viewFrame" << viewFrame << "supportAbove" << editor->property("supportAbove")
            << "contentHeight" << support->property("contentHeight") << "height" << support->height();
        if (supportFrame.isEmpty() || !viewFrame.adjusted(-1, -1, 1, 1).contains(supportFrame)
            || supportFrame.intersects(fieldFrame)) {
            fail("inline error support leaves pane or overlaps anchored field"); return;
        }
        auto* scrollContent = qobject_cast<QQuickItem*>(object(support->property("contentItem")));
        if (!scrollContent) { fail("error support real scroll content unavailable"); return; }
        const bool overflow = scrollContent->property("contentHeight").toReal() > scrollContent->height() + 1;
        qWarning() << "tree-rename error overflow" << overflow << "contentHeight" << scrollContent->property("contentHeight")
            << "viewportHeight" << scrollContent->height() << "contentY" << scrollContent->property("contentY");
        capture(".error.png", overflow ? 26 : 10); return;
    }
    if (stage == 26) {
        if (!readyFrame()) return;
        auto* editor = view->findChild<QQuickItem*>("newFolderEditor");
        auto* support = editor ? editor->findChild<QQuickItem*>("renameSupportScroll") : nullptr;
        auto* content = support ? qobject_cast<QQuickItem*>(object(support->property("contentItem"))) : nullptr;
        if (!content || !persistentField || persistentField != field || field->property("text").toString() != typed
            || !view->property("newFolderEditing").toBool() || editor->property("targetUri").toString() != firstUri) {
            fail("error tail scroll lost real editor/draft/source"); return;
        }
        if (content->property("moving").toBool()) return;
        QVariant slotValue;
        if (!QMetaObject::invokeMethod(view, "renameNameSlot", Q_RETURN_ARG(QVariant, slotValue), Q_ARG(QVariant, QVariant(firstUri)))) {
            fail("error tail source slot unavailable"); return;
        }
        auto* slot = qobject_cast<QQuickItem*>(object(slotValue));
        if (!slot || qAbs(field->mapRectToScene(QRectF(0, 0, field->width(), field->height())).center().y()
            - slot->mapRectToScene(QRectF(0, 0, slot->width(), slot->height())).center().y()) > 1) {
            fail("scrolling error support moved anchored field"); return;
        }
        const auto contentHeight = content->property("contentHeight").toReal();
        const auto contentY = content->property("contentY").toReal();
        qWarning() << "tree-rename error tail position" << "wheel" << errorWheels << "contentY" << contentY
            << "viewportHeight" << content->height() << "contentHeight" << contentHeight;
        if (errorWheels > 0 && contentY + content->height() >= contentHeight - 1) {
            std::fprintf(stderr, "PASS: Tree rename overflowing error tail reached by real wheel with anchored field and retained draft\n");
            capture(".error-tail.png", 10); return;
        }
        if (errorWheels >= 30) { fail("real error-panel wheel did not reveal message tail"); return; }
        const auto point = content->mapToScene(QPointF(content->width() * .5, content->height() * .5));
        const auto global = window->mapToGlobal(point);
        static ulong timestamp = 2400000; timestamp += 100;
        QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(timestamp); QCoreApplication::sendEvent(window, &hover);
        QWheelEvent wheel(point, global, QPoint(), QPoint(0, -1200), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
        wheel.setTimestamp(timestamp + 1); QCoreApplication::sendEvent(window, &wheel);
        ++errorWheels; barrierStage = -1; return;
    }
    if (stage == 24) {
        if (!readyFrame()) return;
        auto* parent = rowFor(targetUri);
        auto* child = rowFor(targetUri + "/dangling");
        if (!parent || !child || metadata(parent).value("loading").toBool()) return;
        auto expectedParent = QJsonDocument::fromJson(captured.toUtf8()).array();
        auto expectedChild = QJsonDocument::fromJson(childReceipt.toUtf8()).array();
        if (expectedParent.size() != 1 || expectedChild.size() != 1) { fail("captured receipt schema changed"); return; }
        auto parentRecord = expectedParent[0].toObject(); parentRecord["uri"] = targetUri;
        auto childRecord = expectedChild[0].toObject(); childRecord["uri"] = targetUri + "/dangling";
        const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
        QString lead;
        if (actual != QJsonArray({parentRecord, childRecord}) || !parent->property("selected").toBool()
            || !child->property("selected").toBool() || view->property("selectionCount").toInt() != 2
            || view->property("retainedSelectionCount").toInt() != 2
            || !QMetaObject::invokeMethod(model, "treeSelectionLeadUri", Q_RETURN_ARG(QString, lead))
            || lead != targetUri || tree->property("currentUri").toString() != targetUri) {
            fail("expanded rename did not preserve exact descendant receipt and parent lead/cursor"); return;
        }
        std::fprintf(stderr, "TREE_RENAME_RETAINED_BEFORE=%s\nTREE_RENAME_RETAINED_AFTER=%s\n",
            qPrintable(childReceipt), qPrintable(sources()));
        std::fprintf(stderr, "PASS: Tree rename retained hidden descendant original identity, parent lead and cursor after physical expansion\n");
        capture(".result.png", 12); return;
    }
    if (stage == 10) { stage = 11; key(Qt::Key_Escape); return; }
    if (stage == 11) {
        if (view->property("newFolderEditing").toBool() || !readyFrame()) return;
        capture(".result.png", 12); return;
    }
    if (stage == 12) {
        stage = -1;
        std::fprintf(stderr, "PASS: Tree rename real input case=%s route=%s; persistent name-anchored editor, settled selection/cursor checked for success\n", qPrintable(mode), mouseRename ? "menu" : "F2");
        finishSmoke(0); return;
    }
    return;
}
