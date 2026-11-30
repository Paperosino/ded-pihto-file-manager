// Owns its wakeups before the generic smoke gate. Actual input; disk oracle is Python.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ENTRY_COMPLETION") == 1) {
    struct EntryCompletionProbe {
        int stage = 0, barrierStage = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 5100000;
        bool connected = false, dispatching = false, wakePending = false;
        QElapsedTimer deadline;
        QPointer<QObject> owner;
        QJsonObject admission, terminal;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static EntryCompletionProbe p;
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
    const bool newerPointer = qEnvironmentVariable("HICS_FM_TEST_ENTRY_COMPLETION_CASE") == "latest-pointer";
    const auto draft = QStringLiteral("created-folder");
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* field = view ? view->findChild<QQuickItem*>("newFolderName") : nullptr;
    auto* filter = root->findChild<QQuickItem*>("filterNeedle");
    auto fail = [&](const char* reason) {
        qWarning() << "entry-completion stage" << p.stage << reason << "focus" << window->activeFocusItem()
            << "busy" << model->property("creatingDirectory") << "error" << model->property("creationError");
        p.stage = -1;
        QCoreApplication::exit(908);
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline"); return; }
    if (!view || !field || !filter) { fail("missing real controls"); return; }
    const auto home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../entry-completion-fixture")) {
        fail("private disk fixture marker required"); return;
    }
    auto readyFrame = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto rect = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()))
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(parent->mapRectToScene(QRectF(0, 0, parent->width(), parent->height())));
        if (rect.isEmpty()) return false;
        const auto point = rect.center();
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(p.timestamp++); press.setTimestamp(p.timestamp++); release.setTimestamp(p.timestamp++);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    auto contentFocus = [&] {
        auto* focus = window->activeFocusItem();
        while (focus && focus != view) focus = focus->parentItem();
        return focus == view && !field->hasActiveFocus() && !filter->hasActiveFocus();
    };
    auto snapshot = [&] {
        return QJsonObject{{"frame", qint64(p.frame)}, {"filterFocus", filter->hasActiveFocus()},
            {"contentFocus", contentFocus()}, {"editorOpen", view->property("newFolderEditing").toBool()},
            {"creatingDirectory", model->property("creatingDirectory").toBool()},
            {"inputRevision", view->property("externalInputRevision").toDouble()},
            {"ownerUnchanged", p.owner == model}};
    };
    if (p.stage == 0) {
        if (!root->property("fontsReady").toBool() || !window->isActive() || model->property("busy").toBool()
            || model->property("refreshing").toBool() || model->property("count").toInt() != 3) return;
        p.owner = model;
        key(Qt::Key_2, Qt::ControlModifier); p.stage = 1; return;
    }
    if (p.stage == 1) {
        if (!readyFrame() || view->property("switching").toBool()) return;
        if (view->property("mode").toString() != "list") { fail("real Ctrl2 did not select details"); return; }
        if (!click(root->findChild<QQuickItem*>("filterButton"))) { fail("actual filter button unavailable"); return; }
        p.stage = 2; return;
    }
    if (p.stage == 2) {
        if (!readyFrame()) return;
        if (!filter->hasActiveFocus()) { fail("actual filter button did not open filter"); return; }
        key(Qt::Key_N, Qt::ControlModifier | Qt::ShiftModifier); p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!readyFrame()) return;
        if (!field->hasActiveFocus() || !view->property("newFolderEditing").toBool()
            || view->property("renamingEntry").toBool()) { fail("real create shortcut did not open focused mkdir editor"); return; }
        key(Qt::Key_A, Qt::ControlModifier);
        for (const auto character : draft) key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
        if (field->property("text").toString() != draft) { fail("real typing did not reach mkdir field"); return; }
        const auto admittedRevision = view->property("externalInputRevision").toDouble();
        key(Qt::Key_Return);
        if (!model->property("creatingDirectory").toBool()) { fail("Enter did not admit mkdir before newer input"); return; }
        if (newerPointer && (!click(filter) || !filter->hasActiveFocus())) { fail("same-dispatch actual filter click failed"); return; }
        p.admission = snapshot();
        p.admission.insert("revisionBeforeEnter", admittedRevision);
        p.admission.insert("draft", draft);
        std::fprintf(stderr, "CONTROLLED MKDIR: real Enter creating=true%s in same dispatch\n", newerPointer ? " then actual filter click" : " without newer input");
        p.stage = 4; return;
    }
    if (p.stage == 4) {
        if (model->property("creatingDirectory").toBool()) return;
        // Arm only after terminal observation: no pre-completion frame can pass.
        if (!readyFrame()) return;
        p.terminal = snapshot();
        p.terminal.insert("completionBarrier", qint64(p.barrier));
        if (view->property("newFolderEditing").toBool() || !model->property("creationError").toString().isEmpty()
            || (newerPointer ? !filter->hasActiveFocus() : !contentFocus())) {
            fail("first terminal fresh frame lost intended mkdir completion focus"); return;
        }
        p.stage = 5; return;
    }
    if (p.stage == 5) {
        if (!readyFrame() || model->property("busy").toBool() || model->property("refreshing").toBool()) return;
        QVariant sources;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, sources));
        const auto selected = QJsonDocument::fromJson(sources.toString().toUtf8()).array();
        QString current;
        QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, current), Q_ARG(int, view->property("currentIndex").toInt()));
        const auto target = qEnvironmentVariable("HICS_FM_TEST_ENTRY_COMPLETION_TARGET");
        if (selected.size() != 1 || selected[0].toObject().value("uri").toString() != target || current != target) return;
        if (p.owner != model || (newerPointer ? !filter->hasActiveFocus() : !contentFocus())) { fail("publication changed owner or intended focus"); return; }
        QJsonObject evidence{{"case", newerPointer ? "latest-pointer" : "normal"}, {"admission", p.admission},
            {"firstTerminalFrame", p.terminal}, {"finalFocus", snapshot()}, {"selected", selected}, {"currentUri", current}};
        QFile output(m_output + ".json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(evidence).toJson()) < 0) { fail("evidence write failed"); return; }
        output.close();
        p.stage = 6;
        p.grab = window->contentItem()->grabToImage();
        if (!p.grab) { fail("result grab unavailable"); return; }
        connect(p.grab.data(), &QQuickItemGrabResult::ready, this, [this] {
            if (!p.grab->saveToFile(m_output + ".png")) { QCoreApplication::exit(908); return; }
            p.grab.clear(); p.stage = -1;
            std::fprintf(stderr, "PASS: mkdir entry completion real Enter preserves intended focus and published identity\n");
            QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
