// Separate-process real-root acceptance. The external driver owns disk/restart oracles.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_RENAME_SELECTION_MENU")) {
    static int stage = 0;
    static bool dispatching = false;
    static int navigationMoves = 0;
    static int scrollMoves = 0;
    static ulong inputTimestamp = 90000;
    static QElapsedTimer lifetime;
    static bool observingFrames = false;
    static quint64 frames = 0, barrier = 0;
    static int barrierStage = -1;
    if (!observingFrames) {
        observingFrames = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    if (!lifetime.isValid()) lifetime.start();
    if (lifetime.elapsed() > 12000) { QCoreApplication::exit(860); return; }
    QTimer::singleShot(25, this, &SmokeProbe::check);
    if (dispatching || stage < 0) return;
    QScopedValueRollback<bool> dispatchGuard(dispatching, true);
    auto fail = [&](const char* message) {
        std::fprintf(stderr, "rename-selection-menu stage %d: %s\n", stage, message);
        const int failedStage = stage;
        stage = -1;
        const auto prefix = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".failure";
        QFile evidence(prefix + ".json");
        const QJsonObject state{{"stage", failedStage}, {"reason", QString::fromUtf8(message)},
            {"phase", qEnvironmentVariable("HICS_FM_SMOKE_RENAME_SELECTION_MENU")},
            {"activeFocus", window->activeFocusItem() ? window->activeFocusItem()->objectName() : QString()}};
        if (!evidence.open(QIODevice::WriteOnly) || evidence.write(QJsonDocument(state).toJson()) < 0)
            qWarning() << "rename-selection-menu failure JSON unavailable" << evidence.fileName() << evidence.errorString();
        evidence.close();
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { qWarning() << "rename-selection-menu failure capture unavailable" << prefix; QCoreApplication::exit(861); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, prefix] {
            const auto path = prefix + ".png";
            qWarning() << "rename-selection-menu failure PNG" << path << "saved" << m_copyJobGrab->saveToFile(path);
            m_copyJobGrab.clear(); QCoreApplication::exit(861);
        });
        // Bounds failure diagnostics only, never readiness or event synchronization.
        QTimer::singleShot(1000, this, [this] {
            if (m_copyJobGrab) { qWarning() << "rename-selection-menu failure PNG capture deadline"; QCoreApplication::exit(861); }
        });
    };
    const QString phase = qEnvironmentVariable("HICS_FM_SMOKE_RENAME_SELECTION_MENU");
    const bool initial = qEnvironmentVariableIntValue("HICS_FM_RENAME_SELECTION_EXPECTED") == 1;
    auto* preferences = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* mainMenu = root->findChild<QObject*>("viewMenu");
    auto* menu = root->findChild<QObject*>("viewOptionsMenu");
    auto* options = root->findChild<QQuickItem*>("viewOptionsAction");
    auto* button = root->findChild<QQuickItem*>("viewButton");
    auto* action = root->findChild<QQuickItem*>("renameSelectBasenameOnlyAction");
    if (!preferences || !view || !mainMenu || !menu || !options || !button || !action) { fail("missing product control"); return; }
    auto frameReady = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frames; window->update(); return false; }
        if (frames <= barrier) { window->update(); return false; }
        return true;
    };
    auto pointer = [&](QQuickItem* target) {
        if (!target || !target->isVisible() || !target->isEnabled() || !target->window()) return false;
        const auto point = target->mapToScene(QPointF(target->width()/2, target->height()/2));
        inputTimestamp += 1000;
        QMouseEvent hover(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(inputTimestamp++); press.setTimestamp(inputTimestamp++); release.setTimestamp(inputTimestamp++);
        QCoreApplication::sendEvent(target->window(), &hover);
        QCoreApplication::sendEvent(target->window(), &press);
        const bool delivered = target->property("down").toBool();
        QCoreApplication::sendEvent(target->window(), &release);
        return delivered;
    };
    if (stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../rename-selection-fixture")) {
            fail("not a private preferences fixture"); return;
        }
        if (phase != "write" && phase != "keyboard" && phase != "read" && phase != "failure") { fail("unknown phase"); return; }
        if (!preferences->property("ready").toBool() || preferences->property("busy").toBool()
            || model->property("count").toInt() != 3 || !root->property("fontsReady").toBool()) return;
        if (preferences->property("renameSelectBasenameOnly").toBool() != initial) {
            fail("loaded preference differs from disk oracle"); return;
        }
        stage = 1;
        return;
    }
    if (stage == 1) {
        if (!pointer(button)) { fail("cannot click View toolbar"); return; }
        stage = 21; return;
    }
    if (stage == 21 || stage == 22) {
        if (!mainMenu->property("opened").toBool() || !frameReady()) return;
        const int next = stage == 21 ? 2 : 5;
        if (menu->property("opened").toBool()) { stage = next; navigationMoves = 0; return; }
        if (phase == "keyboard" && !options->property("activeFocus").toBool()) {
            std::fprintf(stderr, "preferences options key step=%d current=%d entryFocus=%d active=%s childOpen=%d\n", navigationMoves,
                mainMenu->property("currentIndex").toInt(), options->hasActiveFocus(),
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "none", menu->property("opened").toBool());
            if (++navigationMoves > mainMenu->property("count").toInt() + 2) { fail("keyboard cannot reach options submenu"); return; }
            QKeyEvent down(QEvent::KeyPress, Qt::Key_Down, Qt::NoModifier), up(QEvent::KeyRelease, Qt::Key_Down, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
            return;
        }
        stage = next;
        navigationMoves = 0;
        if (phase == "keyboard") {
            QKeyEvent down(QEvent::KeyPress, Qt::Key_Right, Qt::NoModifier), up(QEvent::KeyRelease, Qt::Key_Right, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
        } else if (!pointer(options)) { fail("cannot open native options submenu"); return; }
        return;
    }
    if (stage == 2) {
        if (!menu->property("opened").toBool() || !frameReady()) return;
        if (action->property("checked").toBool() != initial) { fail("menu check differs from effective policy"); return; }
        if (phase == "read") { stage = 5; return; }
        if (phase != "keyboard") {
            auto* viewport = qobject_cast<QQuickItem*>(menu->property("contentItem").value<QObject*>());
            if (!viewport || !viewport->window()) { fail("missing menu viewport"); return; }
            // A click during kinetic scrolling first stops Flickable. Wait for the
            // observed end of movement before targeting a stable menu row.
            if (viewport->property("moving").toBool()) return;
            const auto clip = viewport->mapRectToScene(viewport->boundingRect());
            const auto row = action->mapRectToScene(action->boundingRect());
            if (!clip.contains(row.center())) {
                if (++scrollMoves > menu->property("count").toInt()) {
                    qWarning() << "menu wheel state" << viewport->property("contentY") << viewport->property("contentHeight")
                        << viewport->height() << viewport->property("interactive") << clip << row;
                    fail("wheel did not reveal preference"); return;
                }
                const auto point = viewport->mapToScene(QPointF(viewport->width()/2, viewport->height()/2));
                const int direction = row.center().y() > clip.bottom() ? -1 : 1;
                inputTimestamp += 120;
                QMouseEvent hover(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
                hover.setTimestamp(inputTimestamp++);
                QCoreApplication::sendEvent(viewport->window(), &hover);
                // Physical mouse wheels have angle deltas and NoScrollPhase.
                // An immediate ScrollEnd cancels Flickable's timeline before a frame.
                QWheelEvent wheel(point, point, QPoint(), QPoint(0, direction * 120), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                wheel.setTimestamp(inputTimestamp++);
                QCoreApplication::sendEvent(viewport->window(), &wheel);
                return;
            }
        }
        stage = 3;
        if (phase == "keyboard") {
            // Qt 6.12 QQuickMenu implements Up/Down, not End. Navigate the actual
            // menu until its delegate owns focus; never force focus or call its slot.
            stage = 20;
            return;
        }
        if (!pointer(action)) { fail("cannot click actual menu item"); return; }
        return;
    }
    if (stage == 20) {
        const bool focused = action->property("activeFocus").toBool();
        if (!focused && ++navigationMoves > menu->property("count").toInt() + 2) {
            fail("arrow navigation did not reach the preference"); return;
        }
        const int code = focused ? Qt::Key_Space : Qt::Key_Down;
        if (focused) stage = 3;
        QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier);
        QKeyEvent release(QEvent::KeyRelease, code, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return;
    }
    if (stage == 3) {
        if (preferences->property("busy").toBool()) return;
        const bool expected = phase == "failure" ? initial : !initial;
        if (preferences->property("renameSelectBasenameOnly").toBool() != expected) {
            fail("save result did not reach committed policy"); return;
        }
        const bool error = !preferences->property("error").toString().isEmpty();
        if (error != (phase == "failure")) { fail("save failure/success was misreported"); return; }
        if (error) {
            auto* label = root->findChild<QQuickItem*>("preferencesErrorLabel");
            if (!label || !label->isVisible() || label->property("text").toString().isEmpty()) {
                fail("save failure has no visible explanation"); return;
            }
        }
        stage = 4; return;
    }
    if (stage == 4) {
        if (!mainMenu->property("visible").toBool()) {
            if (!pointer(button)) { fail("cannot reopen View menu"); return; }
        }
        if (!mainMenu->property("opened").toBool()) return;
        navigationMoves = 0;
        stage = 22; return;
    }
    if (stage == 5) {
        if (!menu->property("opened").toBool() || !frameReady()) return;
        const bool expected = (phase == "write" || phase == "keyboard") ? !initial : initial;
        if (action->property("checked").toBool() != expected) { fail("reopened menu lost persisted state"); return; }
        stage = 6;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("cannot grab actual preferences UI"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, phase] {
            const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".png";
            const bool saved = m_copyJobGrab->saveToFile(path);
            if (!saved) {
                const auto failurePath = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".failure.png";
                const bool failureSaved = m_copyJobGrab->saveToFile(failurePath);
                qWarning() << "rename-selection-menu PNG save failed" << path
                    << "fallback" << failurePath << "saved" << failureSaved;
                QFile evidence(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".failure.json");
                const QJsonObject state{{"reason", "menu PNG save failed"}, {"phase", phase},
                    {"path", path}, {"fallbackPath", failurePath}, {"fallbackSaved", failureSaved}};
                if (!evidence.open(QIODevice::WriteOnly) || evidence.write(QJsonDocument(state).toJson()) < 0)
                    qWarning() << "rename-selection-menu failure JSON unavailable" << evidence.fileName() << evidence.errorString();
                m_copyJobGrab.clear(); QCoreApplication::exit(862); return;
            }
            qInfo() << "rename-selection-menu PNG saved" << path;
            m_copyJobGrab.clear();
            std::fprintf(stderr, "PASS: rename-selection-menu %s through real menu\n", qPrintable(phase));
            QCoreApplication::exit(0);
        });
    }
    return;
}

// Selection-only acceptance. Tab uses model.rs rename_entry's identical-name
// early return (no namespace worker); the driver requires an exact inventory and empty journal.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_SELECTION") == 1) {
    struct RenameSelectionProbe {
        int stage = 0, barrierStage = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 4300000;
        bool connected = false, dispatching = false;
        QElapsedTimer deadline;
        QString draft, target;
        int cursor = -1, start = -1, end = -1;
        QJsonArray evidence;
    };
    static RenameSelectionProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frame; }, Qt::QueuedConnection);
    }
    QTimer::singleShot(20, this, &SmokeProbe::check);
    if (p.dispatching) return;
    QScopedValueRollback<bool> dispatchGuard(p.dispatching, true);
    auto fail = [&](const char* reason) {
        std::fprintf(stderr, "rename-selection stage %d: %s\n", p.stage, reason);
        auto* failedView = root->findChild<QQuickItem*>("folderView");
        auto* failedField = failedView ? failedView->findChild<QQuickItem*>("newFolderName") : nullptr;
        if (failedView) qWarning() << "rename-selection pane" << failedView->property("mode")
            << failedView->property("newFolderEditing") << failedView->property("renameTargetUri");
        if (failedField) qWarning() << "rename-selection field" << failedField->property("text")
            << failedField->property("selectionStart") << failedField->property("selectionEnd")
            << failedField->property("cursorPosition") << failedField->hasActiveFocus();
        auto* prefs = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
        qWarning() << "rename-selection readiness" << model->property("count") << model->property("showHidden")
            << model->property("busy") << model->property("refreshing") << model->property("sorting")
            << root->property("fontsReady") << "frame/barrier" << p.frame << p.barrier << p.barrierStage
            << "preferences" << (prefs ? prefs->property("ready") : QVariant())
            << (prefs ? prefs->property("busy") : QVariant());
        QCoreApplication::exit(865);
    };
    if (p.deadline.elapsed() > 14000) { fail("deadline"); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* preferences = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    if (!view || !preferences) { fail("missing product objects"); return; }
    auto* field = view->findChild<QQuickItem*>("newFolderName");
    const QString mode = qEnvironmentVariable("HICS_FM_RENAME_SELECTION_VIEW");
    const QString scenario = qEnvironmentVariable("HICS_FM_RENAME_SELECTION_CASE");
    const bool initial = qEnvironmentVariableIntValue("HICS_FM_RENAME_SELECTION_EXPECTED") == 1;
    const QString expectedText = qEnvironmentVariable("HICS_FM_RENAME_SELECTION_TEXT");
    auto key = [&](int code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, mods), release(QEvent::KeyRelease, code, mods);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled() || !item->window()) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        const auto global = item->window()->mapToGlobal(point);
        p.timestamp += 1000;
        QMouseEvent hover(QEvent::MouseMove, point, global, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, global, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, global, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(p.timestamp++); press.setTimestamp(p.timestamp++); release.setTimestamp(p.timestamp++);
        QCoreApplication::sendEvent(item->window(), &hover); QCoreApplication::sendEvent(item->window(), &press);
        const bool down = item->property("down").toBool();
        QCoreApplication::sendEvent(item->window(), &release);
        return down;
    };
    auto ready = [&] {
        if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
            || model->property("refreshing").toBool() || model->property("sorting").toBool()) return false;
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto selection = [&] {
        QVariant value;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value));
        return QJsonDocument::fromJson(value.toString().toUtf8()).array();
    };
    auto range = [&](bool basename, const QString& text) {
        const int dot = text.lastIndexOf('.');
        const int end = basename && scenario != "directory" && dot > 0 ? dot : text.size();
        return field && field->property("text").toString() == text
            && field->property("selectionStart").toInt() == 0
            && field->property("selectionEnd").toInt() == end
            && field->property("cursorPosition").toInt() == end;
    };
    auto snapshot = [&] {
        return QJsonObject{{"text", field->property("text").toString()},
            {"start", field->property("selectionStart").toInt()},
            {"end", field->property("selectionEnd").toInt()},
            {"cursor", field->property("cursorPosition").toInt()},
            {"target", view->property("renameTargetUri").toString()}, {"selection", selection()}};
    };
    if (p.stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../rename-selection-fixture")) { fail("not owned fixture"); return; }
        if (!ready() || !preferences->property("ready").toBool() || preferences->property("busy").toBool()) return;
        if (expectedText.startsWith('.') && !model->property("showHidden").toBool()) {
            // Direct Qt key delivery needs its declared content focus setup.
            view->forceActiveFocus();
            key(Qt::Key_H, Qt::ControlModifier);
            p.barrierStage = -1; return;
        }
        if (model->property("count").toInt() != (scenario == "continuation" ? 2 : 1)) return;
        if (preferences->property("renameSelectBasenameOnly").toBool() != initial) { fail("wrong committed preference"); return; }
        // Focus is test setup; all selection/navigation/entry uses actual keys.
        // No item is clicked twice, so setup cannot activate a file.
        view->forceActiveFocus();
        key(mode == "icons" ? Qt::Key_1 : mode == "list" ? Qt::Key_2 : mode == "columns" ? Qt::Key_3 : mode == "tree" ? Qt::Key_4 : Qt::Key_5, Qt::ControlModifier);
        p.stage = 1; return;
    }
    if (p.stage == 1) {
        if (!ready()) return;
        if (view->property("mode").toString() != mode) { fail("actual internal mode differs"); return; }
        key(Qt::Key_Home); p.stage = 2; return;
    }
    if (p.stage == 2) {
        if (!ready()) return;
        const auto selected = selection();
        if (selected.size() != 1 || selected[0].toObject().value("uri").toString()
            != qEnvironmentVariable("HICS_FM_RENAME_SELECTION_SOURCE")) { fail("Home did not select exact source"); return; }
        if (scenario == "mouse-rename") {
            if (!click(root->findChild<QQuickItem*>("renameButton"))) { fail("toolbar Rename unavailable"); return; }
        } else if (scenario == "new-folder") key(Qt::Key_N, Qt::ControlModifier | Qt::ShiftModifier);
        else key(Qt::Key_F2);
        p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!ready()) return;
        if (!field || !field->hasActiveFocus()
            || view->property("renamingEntry").toBool() != (scenario != "new-folder")
            || !view->property("newFolderEditing").toBool()
            || !range(scenario == "new-folder" ? false : initial,
                scenario == "new-folder" ? field->property("text").toString() : expectedText)) {
            fail("initial selection/cursor/text mismatch"); return;
        }
        p.target = view->property("renameTargetUri").toString();
        p.evidence.append(snapshot());
        if (scenario == "reload" || scenario == "continuation") {
            // Inject a normal async preference request while a draft is active.
            // The actual pointer and keyboard preference controls are tested separately.
            p.draft = field->property("text").toString();
            p.start = field->property("selectionStart").toInt(); p.end = field->property("selectionEnd").toInt();
            p.cursor = field->property("cursorPosition").toInt();
            if (!QMetaObject::invokeMethod(preferences, "requestRenameSelectBasenameOnly", Q_ARG(bool, !initial))) { fail("preference request missing"); return; }
            p.stage = 4; return;
        }
        key(Qt::Key_Escape); p.stage = 7; return;
    }
    if (p.stage == 4 || p.stage == 5) {
        if (!ready() || preferences->property("busy").toBool()) return;
        if (preferences->property("renameSelectBasenameOnly").toBool() == initial
            || !preferences->property("error").toString().isEmpty()
            || !field || field->property("text").toString() != p.draft
            || field->property("selectionStart").toInt() != p.start || field->property("selectionEnd").toInt() != p.end
            || field->property("cursorPosition").toInt() != p.cursor
            || view->property("renameTargetUri").toString() != p.target) { fail("preference completion disturbed active draft/range"); return; }
        if (p.stage == 4) {
            if (!QMetaObject::invokeMethod(preferences, "initialize")) { fail("reload method missing"); return; }
            p.stage = 5; return;
        }
        p.evidence.append(snapshot());
        if (scenario == "continuation") { key(Qt::Key_Tab); p.stage = 6; return; }
        key(Qt::Key_Escape); p.stage = 7; return;
    }
    if (p.stage == 6) {
        if (!ready()) return;
        const auto target = qEnvironmentVariable("HICS_FM_RENAME_SELECTION_NEXT_SOURCE");
        if (view->property("renameTargetUri").toString() != target) return;
        if (!field || !field->hasActiveFocus() || !range(!initial, "b-next.txt")) { fail("Tab continuation did not capture current policy"); return; }
        p.evidence.append(snapshot()); key(Qt::Key_Escape); p.stage = 7; return;
    }
    if (p.stage == 7) {
        if (!ready()) return;
        if (view->property("newFolderEditing").toBool() || model->property("creatingDirectory").toBool()
            || !model->property("creationError").toString().isEmpty()) { fail("Escape left editing/mutation/error"); return; }
        QFile output(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".json");
        if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(p.evidence).toJson()) < 0) { fail("evidence write failed"); return; }
        output.close();
        p.stage = 8;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("frame unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".png");
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(866); return; }
            std::fprintf(stderr, "PASS: rename-selection selection and Escape through real keys\n");
            QCoreApplication::exit(0);
        });
    }
    return;
}
