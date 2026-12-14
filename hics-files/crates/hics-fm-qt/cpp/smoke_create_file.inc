// Actual shortcut and background-menu input; independent disk/journal oracle lives in Python.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CREATE_FILE") == 1) {
    struct CreateFileProbe {
        int stage = 0, barrierStage = -1, attempt = 0;
        quint64 frame = 0, barrier = 0;
        int generation = 0;
        ulong timestamp = 6200000;
        bool connected = false, dispatching = false, wakePending = false, cancelCheckpoint = false;
        QElapsedTimer deadline;
        QPointer<QObject> owner;
        QJsonArray attempts;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static CreateFileProbe p;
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
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* editor = view ? view->findChild<QQuickItem*>("newFolderEditor") : nullptr;
    auto* field = editor ? editor->findChild<QQuickItem*>("newFolderName") : nullptr;
    const bool menuCase = qEnvironmentVariable("HICS_FM_TEST_CREATE_FILE_CASE") == "menu-errors";
    auto fail = [&](const char* why) {
        qWarning() << "create-file stage" << p.stage << "attempt" << p.attempt << why
            << "focus" << window->activeFocusItem() << "busy" << model->property("busy")
            << "creating" << model->property("creatingDirectory") << "error" << model->property("creationError")
            << "newFileMode" << (view ? view->property("newFileMode") : QVariant());
        p.stage = -1; QCoreApplication::exit(914);
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline"); return; }
    if (!view || !editor || !field) { fail("missing real editor controls"); return; }
    const auto home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../create-file-fixture")) {
        fail("private disk fixture marker required"); return;
    }
    auto ready = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto pointer = [&](QQuickItem* item, Qt::MouseButton button, bool background = false) {
        if (!item || !item->isVisible() || !item->isEnabled() || !item->window()) return false;
        auto rect = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (rect.width() < 4 || rect.height() < 4) return false;
        const auto point = background ? rect.bottomRight() - QPointF(12, 12) : rect.center();
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(p.timestamp++); press.setTimestamp(p.timestamp++); release.setTimestamp(p.timestamp++);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    auto contextValid = [&] {
        return view->property("newFolderEditing").toBool() && view->property("newFileMode").toBool()
            && !view->property("renamingEntry").toBool() && editor->property("fileMode").toBool()
            && view->property("entryEditOwner").value<QObject*>() == p.owner
            && p.owner == model && view->property("entryEditGeneration").toInt() == p.generation;
    };
    const QStringList collisions{QStringLiteral("occupied.txt"), QStringLiteral("occupied-dir"), QStringLiteral("dangling")};
    const auto draft = menuCase && p.attempt > 0 && p.attempt < 4 ? collisions[p.attempt - 1]
        : p.attempt == 0 && menuCase ? QStringLiteral("cancelled.txt") : QStringLiteral("created-file.txt");
    if (p.stage == 0) {
        if (!root->property("fontsReady").toBool() || !window->isActive() || model->property("busy").toBool()
            || model->property("refreshing").toBool() || model->property("count").toInt() != 4) return;
        p.owner = model;
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_CREATE_FILE_NARROW") == 1) window->resize(640, 620);
        key(Qt::Key_2, Qt::ControlModifier); p.stage = 1; return;
    }
    if (p.stage == 1) {
        if (!ready() || view->property("switching").toBool()) return;
        if (menuCase && (p.attempt == 0 || p.attempt == 4)) {
            if (!pointer(view, Qt::RightButton, true)) { fail("background pointer unavailable"); return; }
            p.stage = 2;
        } else {
            if (qEnvironmentVariableIsSet("HICS_FM_TEST_PORTABLE_KEYS"))
                key(Qt::Key_F12, Qt::ControlModifier | Qt::AltModifier);
            else key(Qt::Key_M, Qt::ControlModifier | Qt::ShiftModifier);
            p.stage = 3;
        }
        return;
    }
    if (p.stage == 2) {
        if (!ready()) return;
        auto* menu = view->findChild<QObject*>("backgroundContextMenu");
        if (!menu || !menu->property("opened").toBool()) return;
        QQuickItem* action = nullptr;
        for (int index = 0; index < menu->property("count").toInt(); ++index) {
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index));
            if (item && item->objectName() == "createFileAction") action = item;
        }
        if (!pointer(action, Qt::LeftButton)) { fail("actual live createFileAction unavailable"); return; }
        p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!ready()) return;
        p.generation = view->property("entryEditGeneration").toInt();
        const auto defaultName = QCoreApplication::translate("FileView", "New file.txt");
        if (!contextValid() || !field->hasActiveFocus() || p.generation <= 0
            || field->property("text").toString() != defaultName
            || field->property("selectionStart").toInt() != 0 || field->property("selectionEnd").toInt() != defaultName.size()) {
            fail("entry must own focused file editor with entire default selected"); return;
        }
        for (const auto character : draft) key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
        if (field->property("text").toString() != draft || !contextValid()) { fail("actual typing changed editing context"); return; }
        if (menuCase && p.attempt == 0) key(Qt::Key_Escape);
        else if (menuCase) {
            if (!pointer(editor->findChild<QQuickItem*>("createFolderConfirm"), Qt::LeftButton)) { fail("actual confirm unavailable"); return; }
        } else key(Qt::Key_Return);
        p.stage = 4; return;
    }
    if (p.stage == 4) {
        if (model->property("creatingDirectory").toBool() || !ready()) return;
        if (menuCase && p.attempt > 0 && p.attempt < 4) {
            if (model->property("creationError").toString().isEmpty()) return;
            if (!contextValid() || !field->hasActiveFocus() || field->property("text").toString() != draft) {
                fail("collision lost draft/owner/generation/focus"); return;
            }
            p.attempts.append(QJsonObject{{"name", draft}, {"rejected", true}, {"generation", p.generation}});
            key(Qt::Key_Escape); p.stage = 5; return;
        }
        if (view->property("newFolderEditing").toBool()) return;
        if (menuCase && p.attempt == 0) { p.attempts.append(QJsonObject{{"cancelled", true}}); p.stage = 5; return; }
        if (!model->property("creationError").toString().isEmpty() || p.owner != model) { fail("creation terminal error/owner"); return; }
        p.stage = 6; return;
    }
    if (p.stage == 5) {
        if (!ready()) return;
        if (view->property("newFolderEditing").toBool() || model->property("creatingDirectory").toBool()) { fail("Escape did not cancel editor"); return; }
        if (p.attempt == 0) {
            if (!p.cancelCheckpoint) {
                QFile marker(m_output + ".cancel-ready");
                if (!marker.open(QIODevice::WriteOnly) || marker.write("cancelled\n") < 0) { fail("cancel checkpoint write"); return; }
                marker.close(); p.cancelCheckpoint = true;
            }
            if (!QFileInfo::exists(m_output + ".cancel-continue")) return;
        }
        ++p.attempt; p.stage = 1; p.barrierStage = -1; return;
    }
    if (p.stage == 6) {
        if (!ready() || model->property("busy").toBool() || model->property("refreshing").toBool()) return;
        QVariant sources;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, sources));
        const auto selected = QJsonDocument::fromJson(sources.toString().toUtf8()).array();
        QString current;
        QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, current), Q_ARG(int, view->property("currentIndex").toInt()));
        const auto target = qEnvironmentVariable("HICS_FM_TEST_CREATE_FILE_TARGET");
        if (selected.size() != 1 || selected[0].toObject().value("uri").toString() != target || current != target) return;
        if (model->property("count").toInt() != 5 || p.owner != model) { fail("fresh model publication missing"); return; }
        QJsonObject evidence{{"case", menuCase ? "menu-errors" : "keyboard"}, {"selected", selected},
            {"currentUri", current}, {"modelCount", 5}, {"attempts", p.attempts}, {"frame", qint64(p.frame)},
            {"editorOpen", view->property("newFolderEditing").toBool()}, {"ownerUnchanged", p.owner == model}};
        QFile output(m_output + ".json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(evidence).toJson()) < 0) { fail("evidence write"); return; }
        output.close(); p.stage = 7;
        p.grab = window->contentItem()->grabToImage();
        if (!p.grab) { fail("capture unavailable"); return; }
        connect(p.grab.data(), &QQuickItemGrabResult::ready, this, [this] {
            if (!p.grab->saveToFile(m_output + ".png")) { QCoreApplication::exit(914); return; }
            p.grab.clear(); p.stage = -1;
            std::fprintf(stderr, "PASS: create-file actual input and fresh selected identity\n"); QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
