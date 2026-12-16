// Separate-process real-root acceptance. The external driver owns disk/restart oracles.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_PREFERENCES")) {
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
    if (dispatching) return;
    QScopedValueRollback<bool> dispatchGuard(dispatching, true);
    auto fail = [&](const char* message) {
        std::fprintf(stderr, "preferences stage %d: %s\n", stage, message);
        QCoreApplication::exit(861);
    };
    const QString phase = qEnvironmentVariable("HICS_FM_SMOKE_PREFERENCES");
    const auto unit = qEnvironmentVariable("HICS_FM_PREF_UNIT");
    const bool units = !unit.isEmpty();
    const bool initial = qEnvironmentVariableIntValue("HICS_FM_PREF_EXPECTED") == 1;
    auto* preferences = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* mainMenu = root->findChild<QObject*>("viewMenu");
    auto* menu = root->findChild<QObject*>(units ? "sizeUnitsMenu" : "viewOptionsMenu");
    auto* options = root->findChild<QQuickItem*>(units ? "sizeUnitsAction" : "viewOptionsAction");
    auto* button = root->findChild<QQuickItem*>("viewButton");
    auto* action = root->findChild<QQuickItem*>(units ? QStringLiteral("sizeUnit-") + unit : QStringLiteral("singleClickOpenAction"));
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
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../preferences-fixture")) {
            fail("not a private preferences fixture"); return;
        }
        if (phase != "write" && phase != "keyboard" && phase != "read" && phase != "failure") { fail("unknown phase"); return; }
        if (!preferences->property("ready").toBool() || preferences->property("busy").toBool()
            || model->property("count").toInt() != 3 || !root->property("fontsReady").toBool()) return;
        if (preferences->property("singleClickOpen").toBool() != initial || view->property("singleClickOpen").toBool() != initial) {
            fail("loaded preference differs from disk oracle"); return;
        }
        const auto expectedError = qEnvironmentVariable("HICS_FM_PREF_EXPECT_ERROR");
        if (!expectedError.isEmpty()) {
            auto* label = root->findChild<QQuickItem*>("preferencesErrorLabel");
            if (preferences->property("error").toString() != expectedError || !label
                || !label->isVisible() || label->property("text").toString().isEmpty()) {
                fail("invalid startup config has no visible diagnostic"); return;
            }
        }
        stage = 1;
        // Restart restores an existing split. The toggle would close it again.
        if (root->property("splitOpen").toBool()) return;
        view->forceActiveFocus();
        QKeyEvent press(QEvent::KeyPress, Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier);
        QKeyEvent release(QEvent::KeyRelease, Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return;
    }
    auto* secondary = root->findChild<QQuickItem*>("folderViewSecondary");
    if (!secondary) return;
    if (stage == 1) {
        if (!root->property("splitOpen").toBool() || secondary->property("singleClickOpen").toBool() != initial) {
            fail("second panel did not inherit the preference"); return;
        }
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
        if (action->property("checked").toBool() != (units ? phase == "read" : initial)) { fail("menu check differs from effective policy"); return; }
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
        const bool expected = units || phase == "failure" ? initial : !initial;
        if (preferences->property("singleClickOpen").toBool() != expected
            || view->property("singleClickOpen").toBool() != expected
            || secondary->property("singleClickOpen").toBool() != expected) {
            fail("save result did not reach both views"); return;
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
        const bool expected = units ? phase != "failure" : ((phase == "write" || phase == "keyboard") ? !initial : initial);
        if (units) {
            FormatHelper oracle;
            oracle.setSizePreference(expected ? unit : QStringLiteral("si"));
            const auto rendered = oracle.dataSize(1536);
            for (auto* pane : {view, secondary}) {
                auto* viewport = pane->findChild<QQuickItem*>("listViewport");
                QQuickItem* row = nullptr;
                if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 1));
                auto* cell = row ? row->findChild<QQuickItem*>("fileSize") : nullptr;
                if (!cell || cell->property("text").toString() != rendered) {
                    qWarning() << "size unit" << unit << "expected" << rendered << "observed" << (cell ? cell->property("text") : QVariant());
                    fail("size policy did not reach both list delegates"); return;
                }
            }
            qInfo() << "PASS live size units in both panels" << rendered;
        }
        if (action->property("checked").toBool() != expected) { fail("reopened menu lost persisted state"); return; }
        stage = 6;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("cannot grab actual preferences UI"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, phase] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(862); return; }
            std::fprintf(stderr, "PASS: preferences %s through real menu and shared split views\n", qPrintable(phase));
            QCoreApplication::exit(0);
        });
    }
    return;
}
