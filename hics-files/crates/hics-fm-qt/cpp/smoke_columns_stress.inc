// Included inside SmokeProbe::check(), after the normal model/window readiness gate.
// This is a bounded real-keyboard depth probe. Explicit activateColumn/contentY
// calls below are controller/state tests, not pointer reachability evidence.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS_STRESS")) {
    static DirectoryReadProbe cachedDirectory;
    struct ColumnsStressState {
        int stage = 0;
        int depth = 1;
        int evictionIndex = 2;
        int loggedEvictionIndex = -1;
        bool done = false;
        QElapsedTimer elapsed;
        QPointer<QObject> originalFirst;
        QPointer<QObject> restoredFirst;
        QPointer<QObject> deepest;
        QString cursorUri;
        QString replacedUri;
        QString replacedReceipt;
        qreal scrollY = 0;
        QString cachedReceipt;
        QString cachedUri;
        QStringList cachedNames;
        qreal cachedScrollY = 0;
        QSharedPointer<QQuickItemGrabResult> frame;
    };
    static ColumnsStressState stress;
    if (!stress.done) {
        auto* stressWindow = qobject_cast<QQuickWindow*>(root);
        auto* stressView = root->findChild<QQuickItem*>("folderView");
        auto* columns = root->findChild<QQuickItem*>("columnsView");
        const auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        const auto fail = [&](int code, const char* reason) {
            qWarning() << "columns stress FAIL" << code << reason << "stage" << stress.stage
                       << "depth" << stress.depth << "evictionIndex" << stress.evictionIndex;
            if (columns) {
                auto* preview = columns->findChild<QObject*>("columnsPreviewModel");
                qWarning() << "columns stress active cursor" << columns->property("currentIndex")
                           << columns->property("currentUri") << "snapshot" << columns->property("previewSnapshot")
                           << "rendered" << columns->property("renderedPreviewSnapshot")
                           << "preview" << (preview ? preview->property("kind") : QVariant())
                           << (preview ? preview->property("requestedUri") : QVariant())
                           << (preview ? preview->property("errorCode") : QVariant())
                           << "frame" << bool(stress.frame);
                QString targetPath = QDir::homePath() + QStringLiteral("/folder");
                for (int i = 1; i < stress.evictionIndex; ++i)
                    targetPath += QStringLiteral("/level-%1").arg(i, 2, 10, QLatin1Char('0'));
                const QString target = QUrl::fromLocalFile(targetPath).toString(QUrl::FullyEncoded);
                const QString literal = QString::fromUtf8(QJsonDocument(QJsonArray{target}).toJson(QJsonDocument::Compact));
                QQmlExpression diagnostic(qmlContext(columns), columns, QStringLiteral(
                    "(function(){const u=%1[0];const s=stateFor(u);const e=cached(u);const m=s.folderModel;"
                    "const a=activeDirectoryModel;return JSON.stringify({activeColumn:activeColumn,"
                    "columnCount:columnCount,cacheCount:cachedModelCount,activeLocation:activeLocation,"
                    "activeSelected:a?a.selectedCount:null,activeBusy:a?a.busy:null,activeRefreshing:a?a.refreshing:null,activeCount:a?a.count:null,"
                    "targetUri:u,targetModel:!!m,targetBusy:m?m.busy:null,targetRefreshing:m?m.refreshing:null,"
                    "targetSorting:m?m.sorting:null,targetCount:m?m.count:null,targetSelected:m?m.selectedCount:null,"
                    "pending:e?e.selectionRestorePending:null,restoring:e?e.restoringSelection:null,"
                    "savedSources:s.selectionSources})})()"
                ).arg(literal));
                qWarning() << "columns stress failure state" << diagnostic.evaluate() << diagnostic.error();
            }
            finishSmoke(code);
        };
        if (!stress.elapsed.isValid()) stress.elapsed.start();
        if (stress.elapsed.elapsed() > 20000) { fail(800, "20 second readiness bound"); return; }
        if (!stressWindow || !stressView) { fail(801, "missing window/view"); return; }
        const auto key = [&](int value, Qt::KeyboardModifiers mods = Qt::NoModifier) {
            QKeyEvent event(QEvent::KeyPress, value, mods);
            QCoreApplication::sendEvent(stressWindow, &event);
        };
        const auto objectProperty = [](QObject* owner, const char* name) -> QObject* {
            if (!owner) return nullptr;
            const QVariant value = owner->property(name);
            if (auto* object = value.value<QObject*>()) return object;
            return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
        };
        std::function<QQuickItem*(QQuickItem*, const QString&)> visualFind =
            [&](QQuickItem* item, const QString& name) -> QQuickItem* {
                if (item->objectName() == name) return item;
                for (auto* child : item->childItems())
                    if (auto* found = visualFind(child, name)) return found;
                return nullptr;
            };
        const auto activate = [&](int index) {
            return QMetaObject::invokeMethod(columns, "activateColumn",
                Q_ARG(QVariant, QVariant(index)), Q_ARG(QVariant, QVariant(true)));
        };
        const auto rowUri = [](QObject* model, int row) {
            QString uri;
            if (model) QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, row));
            return uri;
        };
        const auto settled = [](QObject* model) {
            return model && !model->property("busy").toBool() && !model->property("refreshing").toBool()
                && !model->property("sorting").toBool() && model->property("count").toInt() >= 82;
        };
        const auto activeAt = [&](int index) {
            return columns && columns->property("activeColumn").toInt() == index;
        };
        const auto clickToggle = [&] {
            // Render readiness barrier, not a guessed animation/input delay.
            if (!stress.frame) {
                stress.frame = stressWindow->contentItem()->grabToImage();
                if (stress.frame) connect(stress.frame.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
                return false;
            }
            if (stress.frame->image().isNull()) return false;
            auto* button = visualFind(stressWindow->contentItem(), "columnsPreviewToggle");
            if (!button || !button->isVisible() || !button->isEnabled()) return false;
            const QPointF point = button->mapToScene(QPointF(button->width() / 2, button->height() / 2));
            for (auto* ancestor = button->parentItem(); ancestor; ancestor = ancestor->parentItem())
                if (ancestor->clip() && !ancestor->contains(ancestor->mapFromScene(point))) return false;
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(stressWindow, &press);
            QCoreApplication::sendEvent(stressWindow, &release);
            stress.frame.clear();
            return true;
        };
        auto* active = objectProperty(columns, "activeDirectoryModel");
        if (columns && columns->property("cachedModelCount").toInt() > 32) {
            fail(802, "cache exceeds 32"); return;
        }
        switch (stress.stage) {
        case 0:
            stressView->forceActiveFocus(); key(Qt::Key_3, Qt::ControlModifier);
            stress.stage = 1; tick(); return;
        case 1:
            if (!columns || !active || active->property("busy").toBool()) { tick(); return; }
            if (!rowUri(active, 0).endsWith("/folder")) { fail(803, "HOME first visible entry must be folder"); return; }
            columns->setProperty("previewEnabled", true);
            columns->setProperty("diagnosticBranchChanges", true);
            columns->forceActiveFocus(); key(Qt::Key_Home); key(Qt::Key_Right);
            if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS_CLOSE_LOADING")) {
                // No event-loop turn between Right and this assertion: the new
                // child's listing must actually be pending when the window closes.
                const QString literal = QString::fromUtf8(QJsonDocument(QJsonArray{rowUri(active, 0)})
                    .toJson(QJsonDocument::Compact));
                QQmlExpression childReady(qmlContext(columns), columns, QStringLiteral(
                    "(function(){const u=%1[0];const m=stateFor(u).folderModel;"
                    "return columnCount===2 && !!m && m.busy && locationKey(m.location)===u})()"
                ).arg(literal));
                if (!childReady.evaluate().toBool() || childReady.hasError()) {
                    fail(822, "close-during-listing did not observe the exact busy child model"); return;
                }
                stress.done = true;
                stressWindow->close();
                return;
            }
            stress.stage = 2; tick(); return;
        case 2: {
            if (!activeAt(1) || !settled(active)) { tick(); return; }
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
            if (!list || list->height() <= 0) { tick(); return; }
            stress.originalFirst = active;
            stress.cursorUri = rowUri(active, 0);
            // Finish the initial keyboard/delegate restoration before admitting the
            // independent scroll baseline. Home deliberately reveals row zero.
            columns->forceActiveFocus(); key(Qt::Key_Home);
            stress.frame = stressWindow->contentItem()->grabToImage();
            if (!stress.frame) { fail(804, "initial scroll frame request"); return; }
            connect(stress.frame.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
            stress.stage = 21; return;
        }
        case 21: {
            if (!stress.frame || stress.frame->image().isNull()) { tick(); return; }
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
            if (!list || !activeAt(1) || !settled(active)) { tick(); return; }
            stress.frame.clear();
            stress.scrollY = columns->property("rowHeight").toReal() * 10 + 7;
            list->setProperty("contentY", stress.scrollY);
            // This is a controller scroll/commit, not a fabricated mouse gesture.
            // A direct contentY write emits no Flickable movementEnded signal.
            if (!QMetaObject::invokeMethod(columns, "savePosition", Q_ARG(QVariant, QVariant(1)))) {
                fail(804, "commit independent controller scroll"); return;
            }
            stress.frame = stressWindow->contentItem()->grabToImage();
            if (!stress.frame) { fail(804, "scroll baseline frame request"); return; }
            connect(stress.frame.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
            stress.stage = 22; return;
        }
        case 22: {
            if (!stress.frame || stress.frame->image().isNull()) { tick(); return; }
            stress.frame.clear();
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
            if (!list || qAbs(list->property("contentY").toReal() - stress.scrollY) > 1
                    || columns->property("currentIndex").toInt() != 0) {
                fail(804, "independent scroll baseline did not survive a rendered frame"); return;
            }
            stress.stage = 3; tick(); return;
        }
        case 3:
            if (!activeAt(stress.depth) || !settled(active)) { tick(); return; }
            if (stress.depth == 63) {
                if (columns->property("columnCount").toInt() != 64 || stress.originalFirst) {
                    fail(805, "depth/cache did not evict first model"); return;
                }
                stress.deepest = active;
                key(Qt::Key_Home); key(Qt::Key_Right); // actual attempt at the 65th directory
                stress.stage = 4; tick(); return;
            }
            if (stress.depth == 1) {
                auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
                qWarning() << "columns stress baseline before Right" << "expectedY" << stress.scrollY
                           << "actualY" << (list ? list->property("contentY") : QVariant());
                if (!list || qAbs(list->property("contentY").toReal() - stress.scrollY) > 1
                        || columns->property("currentIndex").toInt() != 0) {
                    fail(804, "independent scroll baseline lost before Right"); return;
                }
            }
            // All fixture directories sort before the ordinary files.
            if (columns->property("currentIndex").toInt() != 0) key(Qt::Key_Home);
            key(Qt::Key_Right); ++stress.depth; tick(); return;
        case 4:
            if (!activeAt(63) || columns->property("columnCount").toInt() != 64
                    || columns->property("error").toString().isEmpty()) {
                fail(806, "65th directory was not observably rejected"); return;
            }
            if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS_CLOSE")) {
                // Real user-window shutdown with the full 64-column chain alive.
                // No forced success exit and no generic screenshot is expected here.
                stress.done = true;
                stressWindow->close();
                return;
            }
            // Preserve the child selection but move the cursor and viewport well
            // away from row zero before exercising the actual Left/Right actions.
            columns->forceActiveFocus(); key(Qt::Key_End, Qt::ControlModifier);
            key(Qt::Key_Up, Qt::ControlModifier);
            stress.frame = stressWindow->contentItem()->grabToImage();
            if (!stress.frame) { fail(807, "cached navigation frame request"); return; }
            connect(stress.frame.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
            stress.stage = 41; return;
        case 41: {
            if (!stress.frame || stress.frame->image().isNull()) { tick(); return; }
            stress.frame.clear();
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-63");
            const int row = columns->property("currentIndex").toInt();
            stress.cachedUri = rowUri(active, row);
            if (!list || !stress.cachedUri.endsWith("/entry-079.txt")
                    || !QMetaObject::invokeMethod(active, "rowSourceSnapshot", Q_RETURN_ARG(QString, stress.cachedReceipt), Q_ARG(int, row))
                    || stress.cachedReceipt.isEmpty()) { fail(807, "cached navigation source receipt"); return; }
            QFile source(QUrl(stress.cachedUri).toLocalFile());
            if (!source.open(QIODevice::ReadOnly) || source.readAll() != QByteArray("columns stress 62:79")) {
                fail(807, "cached navigation disk source"); return;
            }
            stress.cachedNames = QDir(QFileInfo(source).absolutePath()).entryList(QDir::AllEntries | QDir::NoDotAndDotDot, QDir::Name);
            if (stress.cachedNames.size() != 82) { fail(807, "cached navigation namespace precondition"); return; }
            stress.cachedScrollY = list->property("contentY").toReal();
            if (stress.cachedScrollY <= 0) { fail(807, "cached navigation did not scroll"); return; }
            if (!cachedDirectory.start(QFileInfo(source).absolutePath())) { fail(807, "cache watch"); return; }
            stress.stage = 5;
            key(Qt::Key_Left); tick(); return;
        }
        case 5:
            if (!activeAt(62) || !settled(active)) { tick(); return; }
            stress.stage = 6;
            columns->forceActiveFocus(); key(Qt::Key_Right); tick(); return;
        case 6:
            if (!activeAt(63) || !settled(active)) { tick(); return; }
            if (!cachedDirectory.quiet()) { fail(808, "cached directory was reopened"); return; }
            if (active != stress.deepest) { fail(808, "cached model was recreated"); return; }
            {
                auto* list = visualFind(stressWindow->contentItem(), "columnsList-63");
                int restoredRow = -2;
                if (!QMetaObject::invokeMethod(active, "rowForSourceSnapshot", Q_RETURN_ARG(int, restoredRow), Q_ARG(QString, stress.cachedReceipt))
                        || restoredRow < 0 || !list
                        || list->property("currentIndex").toInt() != restoredRow
                        || columns->property("currentIndex").toInt() != restoredRow
                        || columns->property("currentUri").toString() != stress.cachedUri
                        || qAbs(list->property("contentY").toReal() - stress.cachedScrollY) > 1) {
                    fail(808, "keyboard cached return lost receipt/cursor/scroll"); return;
                }
                const QDir directory(QFileInfo(QUrl(stress.cachedUri).toLocalFile()).absolutePath());
                if (directory.entryList(QDir::AllEntries | QDir::NoDotAndDotDot, QDir::Name) != stress.cachedNames) {
                    fail(808, "keyboard cached return changed namespace"); return;
                }
            }
            activate(1); stress.stage = 7; tick(); return;
        case 7: {
            if (!activeAt(1) || !settled(active)) { tick(); return; }
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
            if (!list || columns->property("currentUri").toString() != stress.cursorUri) { tick(); return; }
            if (qAbs(list->property("contentY").toReal() - stress.scrollY) > 1) {
                QQmlExpression diagnostic(qmlContext(columns), columns, QStringLiteral(
                    "JSON.stringify({savedCursor:stateFor(activeLocation).cursorIdentity,"
                    "savedAnchor:stateFor(activeLocation).anchorIdentity,"
                    "savedOffset:stateFor(activeLocation).offset,"
                    "cursorLookup:activeDirectoryModel.rowForSourceSnapshot(stateFor(activeLocation).cursorIdentity),"
                    "anchorLookup:activeDirectoryModel.rowForSourceSnapshot(stateFor(activeLocation).anchorIdentity)})"));
                qWarning() << "columns stress 809 diagnostic"
                           << "expectedY" << stress.scrollY << "actualY" << list->property("contentY")
                           << "originY" << list->property("originY") << "contentHeight" << list->property("contentHeight")
                           << "height" << list->height() << "count" << active->property("count")
                           << "cursor" << columns->property("currentIndex")
                           << "expectedUri" << stress.cursorUri << "actualUri" << columns->property("currentUri")
                           << diagnostic.evaluate() << diagnostic.error();
                fail(809, "evicted column lost its scroll anchor/offset"); return;
            }
            stress.restoredFirst = active;
            // Cursor-only keys preserve the child selection and the 64-column chain.
            columns->forceActiveFocus(); key(Qt::Key_End, Qt::ControlModifier);
            key(Qt::Key_Up, Qt::ControlModifier); // preview.png is last; entry-079.txt precedes it
            stress.replacedUri = rowUri(active, columns->property("currentIndex").toInt());
            if (!stress.replacedUri.endsWith("/entry-079.txt")) { fail(810, "replacement fixture cursor"); return; }
            if (!QMetaObject::invokeMethod(active, "rowSourceSnapshot", Q_RETURN_ARG(QString, stress.replacedReceipt),
                                          Q_ARG(int, columns->property("currentIndex").toInt())) || stress.replacedReceipt.isEmpty()) {
                fail(810, "missing pre-eviction cursor receipt"); return;
            }
            activate(2); stress.stage = 8; tick(); return;
        }
        case 8:
            if (stress.loggedEvictionIndex != stress.evictionIndex) {
                stress.loggedEvictionIndex = stress.evictionIndex;
                qInfo() << "columns stress reacquire" << stress.evictionIndex
                        << "activeColumn" << columns->property("activeColumn")
                        << "columnCount" << columns->property("columnCount")
                        << "cacheCount" << columns->property("cachedModelCount")
                        << "busy" << (active ? active->property("busy") : QVariant())
                        << "count" << (active ? active->property("count") : QVariant());
            }
            if (!activeAt(stress.evictionIndex) || !settled(active)) { tick(); return; }
            if (++stress.evictionIndex <= 40) { activate(stress.evictionIndex); tick(); return; }
            if (stress.restoredFirst) { fail(811, "second cache pass did not evict cursor model"); return; }
            {
                const QString path = QUrl(stress.replacedUri).toLocalFile();
                const QString replacement = path + QStringLiteral(".stress-replacement");
                QFile file(replacement);
                if (!file.open(QIODevice::WriteOnly) || file.write("replacement inode\n") < 0) {
                    fail(812, "write replacement fixture"); return;
                }
                file.close();
                // Atomic replacement changes identity even if file length happens to match.
                if (::rename(QFile::encodeName(replacement).constData(), QFile::encodeName(path).constData()) != 0) {
                    fail(813, "atomic replacement fixture"); return;
                }
            }
            activate(1); stress.stage = 9; tick(); return;
        case 9: {
            if (!activeAt(1) || !settled(active)) { tick(); return; }
            auto* card = visualFind(stressWindow->contentItem(), "columnsCard-1");
            auto* list = visualFind(stressWindow->contentItem(), "columnsList-1");
            if (!card || !list || objectProperty(card, "positionedModel") != active) { tick(); return; }
            int lookup = -1;
            if (!QMetaObject::invokeMethod(active, "rowForSourceSnapshot", Q_RETURN_ARG(int, lookup),
                                          Q_ARG(QString, stress.replacedReceipt))) {
                fail(814, "missing cursor lookup"); return;
            }
            if (lookup == -1) { tick(); return; }
            // The replacement can sort differently. Require exactly one row at
            // the old URI, with a different receipt that resolves back to it.
            int replacementRow = -1;
            const int count = active->property("count").toInt();
            for (int row = 0; row < count; ++row) {
                if (rowUri(active, row) != stress.replacedUri) continue;
                if (replacementRow >= 0) { fail(814, "duplicate replacement URI"); return; }
                replacementRow = row;
            }
            QString receipt;
            int resolved = -1;
            if (replacementRow < 0
                    || !QMetaObject::invokeMethod(active, "rowSourceSnapshot", Q_RETURN_ARG(QString, receipt),
                                                  Q_ARG(int, replacementRow))
                    || receipt.isEmpty() || receipt == stress.replacedReceipt
                    || !QMetaObject::invokeMethod(active, "rowForSourceSnapshot", Q_RETURN_ARG(int, resolved),
                                                  Q_ARG(QString, receipt))
                    || resolved != replacementRow) {
                fail(814, "missing or invalid replacement receipt"); return;
            }
            if (lookup != -2 || card->property("cursorIdentity").toString() != stress.replacedReceipt
                    || list->property("currentIndex").toInt() != -1
                    || columns->property("currentIndex").toInt() != -1 || !columns->property("currentUri").toString().isEmpty()) {
                fail(814, "replacement inherited the evicted cursor identity"); return;
            }
            activate(63); stress.stage = 10; tick(); return;
        }
        case 10: {
            if (!activeAt(63) || !settled(active)) { tick(); return; }
            auto* card = visualFind(stressWindow->contentItem(), "columnsCard-63");
            if (!card || objectProperty(card, "positionedModel") != active) { tick(); return; }
            if (columns->property("currentUri").toString() != stress.cachedUri) {
                fail(814, "deepest cursor not restored before preview keys"); return;
            }
            columns->forceActiveFocus(); key(Qt::Key_Home); key(Qt::Key_Down);
            stress.stage = 11; tick(); return;
        }
        case 11: {
            if (!activeAt(63) || !settled(active)) { tick(); return; }
            if (active->property("selectedCount").toInt() != 1
                    || columns->property("currentIndex").toInt() != 1
                    || !columns->property("currentUri").toString().endsWith("/entry-000.txt")) {
                fail(815, "Home/Down did not retain the text row"); return;
            }
            auto* preview = columns->findChild<QObject*>("columnsPreviewModel");
            if (!preview || preview->property("busy").toBool() || preview->property("kind").toString() != "text") { tick(); return; }
            if (!preview->property("requestedUri").toString().endsWith("/entry-000.txt")
                    || preview->property("text").toString().isEmpty()) { fail(815, "wrong text preview payload"); return; }
            if (!clickToggle()) { tick(); return; }
            stress.stage = 12; tick(); return;
        }
        case 12: {
            auto* preview = columns->findChild<QObject*>("columnsPreviewModel");
            if (columns->property("previewEnabled").toBool()
                    || !columns->property("renderedPreviewSnapshot").toString().isEmpty()
                    || !preview || !preview->property("kind").toString().isEmpty()) {
                fail(816, "hide preview did not release consumer payload"); return;
            }
            if (!clickToggle()) { tick(); return; }
            stress.stage = 13; tick(); return;
        }
        case 13: {
            auto* preview = columns->findChild<QObject*>("columnsPreviewModel");
            if (!preview || preview->property("busy").toBool() || preview->property("kind").toString() != "text") { tick(); return; }
            columns->forceActiveFocus(); key(Qt::Key_A, Qt::ControlModifier);
            stress.stage = 14; tick(); return;
        }
        case 14:
            if (active->property("selectedCount").toInt() < 2
                    || !columns->property("renderedPreviewSnapshot").toString().isEmpty()) {
                fail(817, "multiselection retained a single-file preview"); return;
            }
            columns->forceActiveFocus(); key(Qt::Key_End);
            stress.stage = 15; tick(); return;
        case 15: {
            auto* preview = columns->findChild<QObject*>("columnsPreviewModel");
            auto* image = visualFind(stressWindow->contentItem(), "columnsPreviewImage");
            if (!preview || preview->property("busy").toBool() || preview->property("kind").toString() != "image"
                    || !image || image->property("status").toInt() != 1) { tick(); return; }
            if (!preview->property("requestedUri").toString().endsWith("/preview.png")) { fail(818, "wrong image preview source"); return; }
            stress.frame = stressWindow->contentItem()->grabToImage();
            if (!stress.frame) { fail(819, "frame request failed"); return; }
            connect(stress.frame.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
            stress.stage = 16; return;
        }
        case 16:
            if (!stress.frame || stress.frame->image().isNull()) { tick(); return; }
            if (!stress.frame->saveToFile(m_output + ".columns-stress.png")) { fail(820, "frame save failed"); return; }
            stress.frame.clear();
            qInfo() << "PASS columns stress: keyboard depth64/depth65 rejection, cache32/reuse,"
                       " keyboard cached Left/Right receipt+scroll+namespace, controller eviction cursor+scroll,"
                       " replacement identity, text/image/mouse toggle/multiselect"
                    << stress.elapsed.elapsed() << "ms";
            stress.done = true;
            tick(); return;
        default: fail(821, "invalid stress stage"); return;
        }
    }
}
