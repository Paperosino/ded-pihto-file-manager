// Routed-window acceptance for REQ-VIEW-061/062 and spec 14 active-pane commands.
// Include before the generic readiness returns: the second model owns its readiness.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE") == 1) {
    static int stage = 0, barrierStage = -1, copyTabs = 0, reportedStage = -1;
    static bool dispatching = false, observingFrames = false;
    static QElapsedTimer deadline;
    static quint64 frames = 0, barrier = 0;
    static QString primaryMode, secondaryFilter, primaryFilter, frozenSources;
    static QString lastTarget;
    static QPointF lastPoint;
    static ulong pointerStamp = 900000;
    if (!deadline.isValid()) deadline.start();
    if (!observingFrames) {
        observingFrames = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* reason) {
        std::fprintf(stderr, "active-pane stage=%d: %s\n", stage, reason);
        const auto* second = root->findChild<QObject*>("folderModelSecondary");
        const auto* secondView = root->findChild<QObject*>("folderViewSecondary");
        std::fprintf(stderr, "active-pane secondaryActive=%d primary=%s secondary=%s secondaryMode=%s focus=%s last=%s(%.1f,%.1f)\n",
            root->property("secondaryActive").toBool(), qPrintable(model->property("location").toString()),
            second ? qPrintable(second->property("location").toString()) : "none",
            secondView ? qPrintable(secondView->property("mode").toString()) : "none",
            window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "none",
            qPrintable(lastTarget), lastPoint.x(), lastPoint.y());
        stage = -1; QCoreApplication::exit(895);
    };
    if (stage < 0) return;
    if (deadline.elapsed() > 35000) { fail("deadline (including secondary readiness)"); return; }
    if (reportedStage != stage) {
        reportedStage = stage;
        std::fprintf(stderr, "active-pane entered stage=%d\n", stage);
    }
    auto object = [](QObject* owner, const char* name) -> QObject* {
        return owner ? owner->findChild<QObject*>(QString::fromLatin1(name)) : nullptr;
    };
    auto valueObject = [](QObject* owner, const char* name) -> QObject* {
        if (!owner) return nullptr;
        const auto value = owner->property(name);
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* primary = object(root, "folderView");
    auto* secondary = valueObject(valueObject(object(root, "secondaryPanelLoader"), "item"), "fileView");
    auto* secondaryModel = valueObject(secondary, "activeDirectoryModel");
    auto* bar = object(root, "filterBar");
    auto* needle = object(bar, "filterNeedle");
    auto ready = [](QObject* item) {
        return item && !item->property("busy").toBool() && !item->property("sorting").toBool()
            && !item->property("refreshing").toBool();
    };
    auto frameReady = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frames; window->update(); return false; }
        if (frames <= barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent down(QEvent::KeyPress, code, modifiers, text), up(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
    };
    auto type = [&](const QString& text) {
        for (const auto ch : text) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
    };
    auto click = [&](QObject* object) {
        auto* item = qobject_cast<QQuickItem*>(object);
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        // Details rows can be wider than their clipped viewport. Click the actual
        // visible intersection, never an off-screen midpoint in the other pane.
        QRectF visible = item->mapRectToScene(item->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* ancestor = item->parentItem(); ancestor; ancestor = ancestor->parentItem())
            if (ancestor->clip()) visible = visible.intersected(ancestor->mapRectToScene(ancestor->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center();
        lastTarget = item->objectName(); lastPoint = point;
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        pointerStamp += 1000;
        for (auto eventType : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(eventType, point, point, eventType == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                eventType == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(pointerStamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto row = [&](QObject* view, QObject* directory, const QString& suffix) -> QQuickItem* {
        auto* projection = valueObject(object(view, "activeViewLoader"), "item");
        auto* viewport = valueObject(projection, "viewport");
        if (!viewport) viewport = object(projection, "listViewport");
        if (!viewport || !directory) return nullptr;
        for (int index = 0; index < directory->property("count").toInt(); ++index) {
            QString uri;
            if (!QMetaObject::invokeMethod(directory, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, index))) return nullptr;
            if (!uri.endsWith(suffix)) continue;
            QQuickItem* delegate = nullptr;
            if (!QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, delegate), Q_ARG(int, index))) return nullptr;
            return delegate && delegate->property("index").toInt() == index
                && delegate->property("entryUri").toString() == uri ? delegate : nullptr;
        }
        return nullptr;
    };
    auto location = [](QObject* directory) { return directory ? directory->property("location").toString() : QString(); };
    const auto home = QDir::homePath();
    const auto right = home + "/folder/right";
    const bool copyFromPrimary = qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_FROM_PRIMARY") == 1;
    const auto expectedTargetFolder = copyFromPrimary ? right : home;
    const auto expectedSourcePath = copyFromPrimary ? home + "/file2.txt" : right + "/right-note.txt";
    const auto expectedTargetPath = expectedTargetFolder + (copyFromPrimary ? "/file2.txt" : "/right-note.txt");
    auto state = [](QObject* directory) {
        QString json;
        if (directory) QMetaObject::invokeMethod(directory, "filterStateJson", Q_RETURN_ARG(QString, json));
        return json;
    };
    auto* address = object(root, "addressField");
    auto navigateAddress = [&](const QString& target) {
        key(Qt::Key_L, Qt::ControlModifier); key(Qt::Key_A, Qt::ControlModifier); type(target); key(Qt::Key_Return);
    };
    if (!primary || !ready(model) || !root->property("fontsReady").toBool()) return;
    if (stage == 0) {
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../active-pane-fixture")) {
            fail("requires private active-pane fixture"); return;
        }
        if (location(model) != home || !row(primary, model, "/file2.txt")) return;
        primaryMode = primary->property("mode").toString();
        stage = 1; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
    }
    if (!secondary || !ready(secondaryModel)) return;
    if (stage == 1) {
        if (!root->property("splitOpen").toBool() || !frameReady()) return;
        auto* target = row(secondary, secondaryModel, "/file2.txt");
        if (!target) return;
        if (!click(target)) { fail("secondary pointer activation unavailable"); return; }
        stage = 2; return;
    }
    if (stage == 2) {
        if (!root->property("secondaryActive").toBool() || valueObject(root, "activeFileView") != secondary) {
            fail("pointer did not activate secondary"); return;
        }
        stage = 3; navigateAddress(right); return;
    }
    if (stage == 3) {
        if (location(secondaryModel) != right || !frameReady()) return;
        if (location(model) != home) { fail("address navigated primary"); return; }
        if (!click(row(secondary, secondaryModel, "/right-note.txt"))) return;
        stage = 4; return;
    }
    // Open and select the actual toolbar menu, with a frame after every popup lifecycle.
    if (stage == 4 || stage == 7 || stage == 10) {
        if (!frameReady()) return;
        if (!click(object(root, "viewButton"))) { fail("view toolbar unavailable"); return; }
        ++stage; return;
    }
    if (stage == 5 || stage == 8 || stage == 11) {
        auto* menu = object(root, "viewMenu");
        if (!menu || !menu->property("opened").toBool() || !frameReady()) return;
        const char* name = stage == 5 ? "viewMode-tree" : stage == 8 ? "viewMode-columns" : "viewMode-list";
        if (!click(object(menu, name))) { fail("view mode mouse action unavailable"); return; }
        ++stage; return;
    }
    if (stage == 6 || stage == 9 || stage == 12) {
        if (object(root, "viewMenu")->property("visible").toBool() || !frameReady()) return;
        const auto expected = stage == 6 ? "tree" : stage == 9 ? "columns" : "list";
        if (secondary->property("mode").toString() != expected || primary->property("mode").toString() != primaryMode) {
            fail("toolbar changed wrong pane mode"); return;
        }
        if (stage == 9) {
            stage = 91; key(Qt::Key_K, Qt::ControlModifier); return;
        }
        ++stage;
        if (stage == 13) key(Qt::Key_Up, Qt::AltModifier);
        return;
    }
    if (stage == 91) {
        if (!needle || !needle->property("activeFocus").toBool() || !frameReady()) return;
        type("right-");
        if (!bar->property("draftPending").toBool()
            || !QJsonDocument::fromJson(state(secondaryModel).toUtf8()).object().value("text").toString().isEmpty()) {
            fail("controlled draft transfer did not start with an unapplied draft"); return;
        }
        // CONTROLLED scheduling regression: invoke the existing mode command in the
        // same stack as typing, before the 50ms debounce can run. Physical mode
        // selection is independently exercised above and again at stage 10.
        stage = 92;
        if (!QMetaObject::invokeMethod(secondary, "setMode", Q_ARG(QVariant, QVariant(QStringLiteral("list"))))) {
            fail("controlled mode transfer invocation failed"); return;
        }
        if (secondary->property("mode").toString() != "list") {
            fail("mode transfer refused after committing draft"); return;
        }
        return;
    }
    if (stage == 92) {
        if (secondary->property("mode").toString() != "list" || !ready(secondaryModel) || !frameReady()) return;
        if (QJsonDocument::fromJson(state(secondaryModel).toUtf8()).object().value("text").toString() != "right-"
            || needle->property("text").toString() != "right-"
            || secondaryModel->property("count").toInt() != 1 || model->property("count").toInt() != 3) {
            fail("controlled mode handoff lost draft or changed inactive model"); return;
        }
        stage = 93; key(Qt::Key_K, Qt::ControlModifier); key(Qt::Key_Escape); return;
    }
    if (stage == 93) {
        if (!QJsonDocument::fromJson(state(secondaryModel).toUtf8()).object().value("text").toString().isEmpty()
            || secondaryModel->property("count").toInt() != 2 || !frameReady()) return;
        stage = 94; key(Qt::Key_Escape); return;
    }
    if (stage == 94) {
        if (bar->property("visibleBar").toBool() || !frameReady()) return;
        stage = 10; return;
    }
    if (stage == 13) {
        if (location(secondaryModel) != home + "/folder" || !frameReady()) return;
        if (location(model) != home) { fail("Up changed primary"); return; }
        stage = 14; key(Qt::Key_Left, Qt::AltModifier); return;
    }
    if (stage == 14) {
        if (location(secondaryModel) != right || !frameReady()) return;
        stage = 15; key(Qt::Key_Right, Qt::AltModifier); return;
    }
    if (stage == 15) {
        if (location(secondaryModel) != home + "/folder" || !frameReady()) return;
        if (!click(row(primary, model, "/file2.txt"))) return;
        stage = 150; return;
    }
    if (stage == 150) {
        if (root->property("secondaryActive").toBool() || valueObject(root, "activeFileView") != primary) {
            fail("primary history pointer activation failed"); return;
        }
        stage = 151; navigateAddress(right + "/nested"); return;
    }
    if (stage >= 151 && stage <= 155) {
        if (location(secondaryModel) != home + "/folder") { fail("primary history changed secondary location"); return; }
        const auto expected = stage == 151 || stage == 153 ? right + "/nested"
            : stage == 152 || stage == 154 ? right : home;
        if (location(model) != expected || !frameReady()) return;
        if (stage == 151) { stage = 152; key(Qt::Key_Up, Qt::AltModifier); return; }
        if (stage == 152) { stage = 153; key(Qt::Key_Left, Qt::AltModifier); return; }
        if (stage == 153) { stage = 154; key(Qt::Key_Right, Qt::AltModifier); return; }
        if (stage == 154) { stage = 155; navigateAddress(home); return; }
        if (model->property("count").toInt() != 3) return;
        if (!click(row(secondary, secondaryModel, "/left-note.txt"))) return;
        stage = 156; return;
    }
    if (stage == 156) {
        if (!root->property("secondaryActive").toBool() || valueObject(root, "activeFileView") != secondary) {
            fail("secondary history pointer reactivation failed"); return;
        }
        stage = 16; navigateAddress(right); return;
    }
    if (stage == 16) {
        if (location(secondaryModel) != right || !frameReady()) return;
        if (!click(row(secondary, secondaryModel, "/right-note.txt"))) return;
        stage = 17; key(Qt::Key_F2); return;
    }
    if (stage == 17) {
        if (!secondary->property("newFolderEditing").toBool()) return;
        if (!secondary->property("renamingEntry").toBool() || primary->property("newFolderEditing").toBool()
            || secondaryModel->property("renameName").toString() != "right-note.txt") { fail("F2 wrong editor owner"); return; }
        stage = 18; key(Qt::Key_Escape); return;
    }
    if (stage == 18) {
        if (secondary->property("newFolderEditing").toBool() || !frameReady()) return;
        stage = 19; key(Qt::Key_F7); return;
    }
    if (stage == 19) {
        if (!secondary->property("newFolderEditing").toBool()) return;
        if (secondary->property("renamingEntry").toBool() || primary->property("newFolderEditing").toBool()) { fail("F7 wrong editor owner"); return; }
        stage = 20; key(Qt::Key_Escape); return;
    }
    if (stage == 20) {
        if (secondary->property("newFolderEditing").toBool() || !frameReady()) return;
        stage = 21; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (stage == 21) {
        if (!needle || !needle->property("activeFocus").toBool() || !frameReady()) return;
        if (!click(object(bar, "filterCase"))) { fail("filter case control unavailable"); return; }
        if (!click(object(bar, "filterMode"))) { fail("filter mode control unavailable"); return; }
        stage = 211; return;
    }
    if (stage == 211) {
        auto* popup = valueObject(object(bar, "filterMode"), "popup");
        if (!popup || !popup->property("opened").toBool() || !frameReady()) return;
        key(Qt::Key_Down); key(Qt::Key_Return); stage = 212; return;
    }
    if (stage == 212) {
        if (!frameReady()) return;
        if (!click(needle)) { fail("filter needle unavailable"); return; }
        type("right-*"); stage = 22; return;
    }
    if (stage == 22) {
        if (secondaryModel->property("count").toInt() != 1 || !frameReady()) return;
        secondaryFilter = state(secondaryModel);
        if (QJsonDocument::fromJson(secondaryFilter.toUtf8()).object().value("text").toString() != "right-*") return;
        // A new pending edit belongs to secondary; changing pane must never apply it to primary.
        key(Qt::Key_A, Qt::ControlModifier); type("pending-secondary");
        if (!click(row(primary, model, "/file2.txt"))) { fail("primary activation unavailable"); return; }
        stage = 23; return;
    }
    if (stage == 23) {
        if (root->property("secondaryActive").toBool() || !frameReady()) return;
        primaryFilter = state(model);
        if (QJsonDocument::fromJson(primaryFilter.toUtf8()).object().value("text").toString() != ""
            || model->property("count").toInt() != 3) { fail("old filter debounce reached primary"); return; }
        stage = 24; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (stage == 24) {
        if (!needle->property("activeFocus").toBool() || !frameReady()) return;
        key(Qt::Key_A, Qt::ControlModifier); type("file2"); stage = 25; return;
    }
    if (stage == 25) {
        if (model->property("count").toInt() != 1 || !frameReady()) return;
        primaryFilter = state(model);
        // Return to secondary by its background, avoiding any pooled delegate.
        if (!click(object(secondary, "viewBackground"))) { fail("secondary background unavailable"); return; }
        stage = 26; return;
    }
    if (stage == 26) {
        if (!root->property("secondaryActive").toBool() || !frameReady()) return;
        const auto secondaryState = QJsonDocument::fromJson(state(secondaryModel).toUtf8()).object();
        const auto retainedState = QJsonDocument::fromJson(secondaryFilter.toUtf8()).object();
        if (state(model) != primaryFilter || needle->property("text").toString() != secondaryState.value("text").toString()
            || secondaryState.value("mode") != retainedState.value("mode")
            || secondaryState.value("caseSensitive") != retainedState.value("caseSensitive")
            || !secondaryState.value("caseSensitive").toBool()) { fail("filter UI/state did not follow owner"); return; }
        // Escape clears only the active pane; restore a selectable secondary row for copy.
        key(Qt::Key_K, Qt::ControlModifier); key(Qt::Key_Escape); stage = 27; return;
    }
    if (stage == 27) {
        if (secondaryModel->property("count").toInt() != 2 || !frameReady()) return;
        if (state(model) != primaryFilter) { fail("secondary filter clear changed primary"); return; }
        stage = 276; key(Qt::Key_K, Qt::ControlModifier); key(Qt::Key_Escape); return;
    }
    if (stage == 276) {
        if (bar->property("visibleBar").toBool() || !frameReady()) return;
        auto* sourceView = copyFromPrimary ? primary : secondary;
        auto* sourceModel = copyFromPrimary ? model : secondaryModel;
        if (!click(row(sourceView, sourceModel, copyFromPrimary ? "/file2.txt" : "/right-note.txt"))) return;
        if (!QMetaObject::invokeMethod(sourceModel, "selectedSourcesJson", Q_RETURN_ARG(QString, frozenSources))) {
            fail("cannot freeze expected active-pane sources"); return;
        }
        stage = 277; return;
    }
    if (stage == 277) {
        if (!frameReady()) return;
        if (copyFromPrimary && (!bar->property("visibleBar").toBool()
                || needle->property("text").toString() != "file2")) {
            fail("remembered active filter stayed invisible after pane activation"); return;
        }
        if (needle->property("activeFocus").toBool()) { fail("restoring filter stole pane focus"); return; }
        stage = 272; return;
    }
    if (stage == 272) {
        auto* button = qobject_cast<QQuickItem*>(object(root, "copyToOtherPanelButton"));
        if (!button || !button->isVisible() || !button->isEnabled()) { fail("copy tooltip target unavailable"); return; }
        const auto point = button->mapToScene(QPointF(button->width()/2, button->height()/2));
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(pointerStamp++); stage = 273;
        QCoreApplication::sendEvent(window, &move); return;
    }
    if (stage == 273) {
        auto* button = object(root, "copyToOtherPanelButton");
        auto* tip = object(button, "toolbarToolTip");
        if (!tip || !tip->property("opened").toBool() || !frameReady()) return;
        auto* label = valueObject(tip, "contentItem");
        if (!label || label->property("textFormat").toInt() != static_cast<int>(Qt::PlainText)
            || !tip->property("text").toString().contains(expectedTargetFolder)
            || tip->property("activeFocus").toBool()) { fail("destination tooltip format/context/focus differs"); return; }
        stage = 274;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("tooltip capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".tooltip.png");
            m_copyJobGrab.clear();
            if (!saved) { stage = -1; QCoreApplication::exit(896); return; }
            stage = qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_MOUSE") == 1 ? 271 : 269;
        });
        return;
    }
    if (stage == 269) {
        stage = 270; key(Qt::Key_L, Qt::ControlModifier); return;
    }
    if (stage == 270) {
        if (!address || !address->property("activeFocus").toBool() || !frameReady()) return;
        if (root->property("secondaryActive").toBool() == copyFromPrimary
            || valueObject(root, "activeFileView") != (copyFromPrimary ? primary : secondary)) {
            fail("address focus changed copy source pane"); return;
        }
        stage = 271; return;
    }
    if (stage == 271) {
        // Discover the real toolbar control through keyboard traversal, then activate it.
        auto* button = object(root, "copyToOtherPanelButton");
        if (!button) { fail("copy-to-other toolbar button missing"); return; }
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_MOUSE") == 1) {
            if (!click(button)) { fail("copy-to-other mouse route unavailable"); return; }
            stage = 28; return;
        }
        if (root->property("secondaryActive").toBool() == copyFromPrimary
            || valueObject(root, "activeFileView") != (copyFromPrimary ? primary : secondary)) {
            fail("Tab traversal changed frozen copy source pane"); return;
        }
        if (button->property("activeFocus").toBool()) {
            stage = 28; key(Qt::Key_Space, Qt::NoModifier, QStringLiteral(" ")); return;
        }
        if (++copyTabs > 80) { fail("copy-to-other unreachable by Tab"); return; }
        key(Qt::Key_Tab); return;
    }
    auto copySnapshotMatches = [&] {
        auto* dialog = object(root, "copyDialog");
        auto* pathField = object(dialog, "copyDestinationPath");
        const auto actualPath = pathField ? pathField->property("text").toString() : QString();
        const auto pathUrl = QUrl(actualPath);
        const auto localPath = pathUrl.isLocalFile() ? pathUrl.toLocalFile() : actualPath;
        const auto destination = location(object(dialog, "copyDestinationModel"));
        const auto actualSources = dialog ? dialog->property("sourcesJson").toString() : QString();
        const bool matches = destination == expectedTargetFolder && QDir::cleanPath(localPath) == expectedTargetFolder
            && QJsonDocument::fromJson(actualSources.toUtf8()) == QJsonDocument::fromJson(frozenSources.toUtf8());
        if (!matches) qWarning() << "active-pane copy snapshot" << "path" << actualPath
            << "destination" << destination << "sources" << actualSources << "expected" << frozenSources;
        return matches;
    };
    if (stage == 28) {
        auto* dialog = object(root, "copyDialog");
        if (!dialog || !dialog->property("opened").toBool() || !frameReady()) return;
        if (!copySnapshotMatches()) { fail("copy-to-other snapshot differs"); return; }
        // CONTROLLED context mutation: a narrow modal covers the other row, so a
        // click at that row's coordinates would legitimately hit the picker.
        // Change only the public pane context to prove the dialog's independence.
        stage = 29;
        if (!root->setProperty("secondaryActive", copyFromPrimary)) fail("controlled pane context change unavailable");
        return;
    }
    if (stage == 29) {
        if (!frameReady()) return;
        if (!copySnapshotMatches()) { fail("copy destination retargeted"); return; }
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_COPY") == 1) {
            if (QFile::exists(expectedTargetPath)) { fail("copy target already exists"); return; }
            if (!click(object(root, "copyStart"))) { fail("copy confirmation unavailable"); return; }
            stage = 291; return;
        }
        stage = 30; key(Qt::Key_Escape); return;
    }
    if (stage == 291) {
        auto* job = valueObject(object(root, "copyDialog"), "reportJob");
        if (!job || job->property("busy").toBool()) return;
        const auto report = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
        const int phase = report.value("phase").toInt();
        if (phase < 3 || phase == 6) return;
        if (phase != 3 || report.value("processed").toInt() != 1 || report.value("copied").toInt() != 1
            || report.value("failed").toInt() != 0) {
            qWarning() << "active-pane copy report" << report;
            fail("copy did not complete exactly one source"); return;
        }
        QFile source(expectedSourcePath), destination(expectedTargetPath);
        if (!source.open(QIODevice::ReadOnly) || !destination.open(QIODevice::ReadOnly)
            || source.size() > 4096 || destination.size() != source.size() || source.readAll() != destination.readAll()) {
            fail("copy bytes differ or source disappeared"); return;
        }
        stage = 30; key(Qt::Key_Escape); return;
    }
    if (stage == 30) {
        if (object(root, "copyDialog")->property("visible").toBool() || !frameReady()) return;
        if (location(model) != home || location(secondaryModel) != right || state(model) != primaryFilter) { fail("inactive pane state changed"); return; }
        if (valueObject(root, "activeFileView") != (copyFromPrimary ? primary : secondary)) {
            fail("dialog returned focus to a different pane"); return;
        }
        stage = 32;
        if (!click(object(root, "clearAllSelectionButton"))) fail("active-pane clear action unavailable");
        return;
    }
    if (stage == 32) {
        if (!frameReady()) return;
        auto* active = copyFromPrimary ? primary : secondary;
        if (valueObject(root, "activeFileView") != active || active->property("selectionCount").toInt() != 0
            || active->property("retainedSelectionCount").toInt() != 0) { fail("clearing selection lost active pane or retained sources"); return; }
        QList<QPointF> corners;
        for (auto* pane : {primary, secondary}) {
            auto* item = qobject_cast<QQuickItem*>(pane);
            if (!item || pane->property("paneFrameRadius").toDouble() <= 3) { fail("pane corner token missing"); return; }
            corners << item->mapToScene(QPointF(1, 1)) << item->mapToScene(QPointF(item->width()-2, 1));
        }
        QQmlExpression surfaceExpression(qmlContext(root), root, QStringLiteral("Theme.surface"));
        const auto surfaceValue = surfaceExpression.evaluate();
        if (surfaceExpression.hasError() || !surfaceValue.canConvert<QColor>()) { fail("cannot read actual canvas color"); return; }
        const QColor surface = surfaceValue.value<QColor>();
        QQmlExpression primaryExpression(qmlContext(root), root, QStringLiteral("Theme.primary"));
        const auto primaryValue = primaryExpression.evaluate();
        if (primaryExpression.hasError() || !primaryValue.canConvert<QColor>()) { fail("cannot read active outline color"); return; }
        const QColor outline = primaryValue.value<QColor>();
        auto* activeItem = qobject_cast<QQuickItem*>(active);
        const QPointF activeEdge = activeItem->mapToScene(QPointF(1, activeItem->height()/2));
        const QSize logicalSize(window->width(), window->height());
        stage = 31;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, corners, surface, outline, activeEdge, logicalSize] {
            if (stage != 31) return;
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            const QImage pixels = m_copyJobGrab->image();
            m_copyJobGrab.clear();
            stage = -1;
            if (!saved) { std::fprintf(stderr, "active-pane: PNG save failed\n"); QCoreApplication::exit(896); return; }
            for (const auto& point : corners) {
                const QPoint pixel(static_cast<int>(point.x() * pixels.width() / logicalSize.width()),
                    static_cast<int>(point.y() * pixels.height() / logicalSize.height()));
                if (!pixels.rect().contains(pixel) || pixels.pixelColor(pixel) != surface) {
                    qWarning() << "active-pane corner bleed" << pixel << "actual" << pixels.pixelColor(pixel) << "expected" << surface;
                    QCoreApplication::exit(897); return;
                }
            }
            const QPoint edgePixel(static_cast<int>(activeEdge.x() * pixels.width() / logicalSize.width()),
                static_cast<int>(activeEdge.y() * pixels.height() / logicalSize.height()));
            if (!pixels.rect().contains(edgePixel) || pixels.pixelColor(edgePixel) != outline) {
                qWarning() << "active-pane outline missing without selection" << edgePixel;
                QCoreApplication::exit(897); return;
            }
            std::fprintf(stderr, "PASS: rendered split header corners match the canvas outside rounded pane outlines\n");
            std::fprintf(stderr, "PASS: active pane remains visibly outlined with zero selected objects\n");
            std::fprintf(stderr, "PASS: active-pane routed pointer/key commands, independent navigation/modes, editor cancellation, filter ownership and copy destination snapshot (%s; route=%s; sourcePane=%s)\n",
                qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_COPY") == 1 ? "copy executed" : "no copy executed",
                qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_MOUSE") == 1 ? "mouse" : "keyboard",
                qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE_FROM_PRIMARY") == 1 ? "primary" : "secondary");
            QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
