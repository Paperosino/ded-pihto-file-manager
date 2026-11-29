// Independent M03 interrupt acceptance. Include before generic listing gates: this
// probe owns its deadline and render readiness even while a view is being replaced.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_INTERRUPT") == 1) {
    static int stage = 0, phase = 0;
    static int closedPhase = -1;
    static int reopenedPhase = -1;
    static bool dispatching = false, connected = false;
    static quint64 frames = 0, barrier = 0;
    static double closingFrom = 0, lastAlpha = 0;
    static QElapsedTimer deadline;
    if (!deadline.isValid()) deadline.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(8, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "menu-interrupt stage=%d phase=%d: %s\n", stage, phase, why);
        if (auto* actual = root->findChild<QObject*>("viewMenu"))
            std::fprintf(stderr, "menu-interrupt actual visible=%d opened=%d alpha=%.5f scale=%.5f focus=%d activeFocus=%d\n",
                actual->property("visible").toBool(), actual->property("opened").toBool(),
                actual->property("opacity").toDouble(), actual->property("scale").toDouble(),
                actual->property("focus").toBool(), actual->property("activeFocus").toBool());
        QCoreApplication::exit(920);
    };
    if (deadline.elapsed() > 20000) { fail("deadline waiting for observed popup state"); return; }
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* menu = root->findChild<QObject*>("viewMenu");
    auto* button = root->findChild<QQuickItem*>("viewButton");
    const QString home = qEnvironmentVariable("HOME");
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../view-motion-fixture")) {
        fail("private HOME and view-motion-fixture marker required"); return;
    }
    if (!view || !menu || !button || !menu->property("opacity").isValid()
        || !menu->property("scale").isValid()) { fail("missing actual Popup contract"); return; }
    const bool reduced = m_engine.rootContext()->contextProperty("hicsReducedMotion").toBool();
    // QQuickPopup forwards opacity/scale to its popupItem (Qt 6.12 qquickpopup_p.h).
    // contentItem.opacity is a different value and cannot witness the transition.
    const double alpha = menu->property("opacity").toDouble();
    const double scale = menu->property("scale").toDouble();
    if (alpha != alpha || alpha < -0.001 || alpha > 1.001 || scale != scale || scale <= 0 || scale > 2) {
        fail("unbounded popup value"); return;
    }
    auto key = [&](int code) {
        QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier), release(QEvent::KeyRelease, code, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled() || item->window() != window) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        static ulong timestamp = 950000;
        timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(timestamp++);
            QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto continuous = [&](double beforeAlpha, double beforeScale) {
        return qAbs(menu->property("opacity").toDouble() - beforeAlpha) < 0.02
            && qAbs(menu->property("scale").toDouble() - beforeScale) < 0.02;
    };
    if (stage == 0) {
        if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
            || frames == 0) { window->update(); return; }
        if (menu->property("visible").toBool()) { fail("fixture starts with open menu"); return; }
        stage = 1;
        if (!click(button)) { fail("native View button unavailable"); return; }
        // Phase zero is sampled synchronously before a rendered animation frame.
        if (phase != 0 && !reduced) return;
    }
    if (stage == 1) {
        const double progress = menu->property("opacity").toDouble();
        if (!menu->property("visible").toBool()) { fail("native View button did not open popup"); return; }
        if (reduced) {
            if (!menu->property("opened").toBool()) return;
            if (qAbs(progress - 1) > 0.001 || qAbs(menu->property("scale").toDouble() - 1) > 0.001) {
                fail("reduced popup did not settle immediately"); return;
            }
        } else if (phase == 4) {
            if (!menu->property("opened").toBool()) return;
        } else if (progress < phase * 0.25) return;
        const double beforeScale = menu->property("scale").toDouble();
        closingFrom = progress;
        lastAlpha = progress;
        stage = 2;
        const bool lifecycleClose = phase == 0 || reduced;
        if (lifecycleClose) {
            if (!QMetaObject::invokeMethod(menu, "close")) { fail("native Popup.close missing"); return; }
        } else key(Qt::Key_Escape);
        std::fprintf(stderr, "menu-interrupt close via=%s visible=%d opened=%d alpha=%.5f scale=%.5f\n",
            lifecycleClose ? "native-lifecycle" : "physical-Escape",
            menu->property("visible").toBool(), menu->property("opened").toBool(),
            menu->property("opacity").toDouble(), menu->property("scale").toDouble());
        if (!reduced && !continuous(progress, beforeScale)) { fail("close jumped from visible value"); return; }
        std::fprintf(stderr, "menu-interrupt observed phase=%d openAlpha=%.5f scale=%.5f\n", phase, progress, beforeScale);
        if (!reduced && phase != 0) return;
    }
    if (stage == 2) {
        const double before = menu->property("opacity").toDouble();
        if (!reduced && before > lastAlpha + 0.002) { fail("closing opacity reversed or reset"); return; }
        lastAlpha = before;
        if (!reduced && phase != 0 && before >= closingFrom - 0.001) return;
        const double beforeScale = menu->property("scale").toDouble();
        stage = 3;
        // Lifecycle stress deliberately invokes native Popup.open(): an exiting
        // overlay consumes a pointer press on the underlying toolbar as dismissal.
        if (!QMetaObject::invokeMethod(menu, "open")) { fail("native Popup.open missing"); return; }
        std::fprintf(stderr, "menu-interrupt reopen visible=%d opened=%d alpha=%.5f scale=%.5f\n",
            menu->property("visible").toBool(), menu->property("opened").toBool(),
            menu->property("opacity").toDouble(), menu->property("scale").toDouble());
        if (!reduced && !continuous(before, beforeScale)) { fail("reopen jumped from visible value"); return; }
        lastAlpha = menu->property("opacity").toDouble();
        return;
    }
    if (stage == 3) {
        if (!reduced && alpha < lastAlpha - 0.002) { fail("reopening opacity reversed or reset"); return; }
        lastAlpha = alpha;
        if (!menu->property("opened").toBool()) return;
        if (qAbs(alpha - 1) > 0.001 || qAbs(scale - 1) > 0.001) { fail("reopened menu failed final geometry"); return; }
        if (reopenedPhase != phase) { reopenedPhase = phase; barrier = frames; window->update(); return; }
        if (frames <= barrier) { window->update(); return; }
        const QString target = phase % 2 == 0 ? QStringLiteral("icons") : QStringLiteral("list");
        barrier = frames;
        stage = 4;
        if (!click(root->findChild<QQuickItem*>(("viewMode-" + target).toUtf8().constData()))) {
            fail("native mode action unavailable after interrupted popup"); return;
        }
        if (view->property("mode").toString() != target) { fail("native mode action deferred or targeted wrong view"); return; }
        return;
    }
    if (stage == 4) {
        if (menu->property("visible").toBool()) return;
        // Frames during exit are not a barrier for queued focus cleanup.
        if (closedPhase != phase) { closedPhase = phase; barrier = frames; window->update(); return; }
        if (frames <= barrier) { window->update(); return; }
        if (!view->hasActiveFocus()) { fail("closed popup did not return focus to active view"); return; }
        if (++phase < 5) { stage = 0; return; }
        barrier = frames;
        stage = 5;
        window->update(); return;
    }
    if (stage == 5) {
        if (frames <= barrier) { window->update(); return; }
        stage = 6;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("settled screenshot unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(921); return; }
            std::fprintf(stderr, "PASS: observed popup open-close-open phases 0/25/50/75/100, continuity, native actions and final focus\n");
            QCoreApplication::exit(0);
        });
    }
    return;
}

// M06 source-over crossfade: the frozen opaque outgoing texture fades above the
// sole current projection. Pixel identity of the frozen capture is a separate
// renderer oracle; these checks inspect actual render objects and routed input.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_MOTION") == 1) {
    static int stage = 0, bursts = 0;
    static bool dispatching = false, connected = false, witnessed = false, capturedFrames = false;
    static bool settledBarrier = false;
    static quint64 frames = 0, barrier = 0;
    static QPointer<QObject> frozen;
    static QImage originalPixels;
    static QString selectedSources;
    static int selectedIndex = -1;
    static QElapsedTimer deadline;
    if (!deadline.isValid()) deadline.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(8, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "view-motion stage=%d bursts=%d: %s\n", stage, bursts, why);
        QCoreApplication::exit(922);
    };
    if (deadline.elapsed() > 20000) { fail("deadline waiting for actual view/render state"); return; }
    if (stage == -1) return; // One owned asynchronous diagnostic grab.
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    const QString home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../view-motion-fixture")) {
        fail("private HOME and view-motion-fixture marker required"); return;
    }
    auto object = [](const QVariant& value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* surface = root->findChild<QQuickItem*>("viewContentSurface");
    auto* loader = root->findChild<QQuickItem*>("activeViewLoader");
    auto* slot0 = root->findChild<QObject*>("viewTextureSlot0");
    auto* slot1 = root->findChild<QObject*>("viewTextureSlot1");
    auto* animation = root->findChild<QObject*>("viewContentCrossfade");
    if (!view || !surface || !loader || !slot0 || !slot1 || !animation
        || !view->property("activeViewTexture").isValid() || !view->property("outgoingViewTexture").isValid()
        || !view->property("outgoingViewOpacity").isValid() || !loader->property("item").isValid()
        || !animation->property("running").isValid()) { fail("missing production M06 API graph"); return; }
    const bool reduced = m_engine.rootContext()->contextProperty("hicsReducedMotion").toBool();
    const bool captureFrames = qEnvironmentVariableIntValue("HICS_FM_SMOKE_CAPTURE_VIEW_FRAMES") == 1;
    auto capture = [&](QQuickItem* target, const QString& suffix, int next) {
        if (!target) { fail("diagnostic capture target missing"); return; }
        stage = -1;
        m_copyJobGrab = target->grabToImage();
        if (!m_copyJobGrab) { fail("diagnostic capture could not start"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, suffix, next] {
            const QImage pixels = m_copyJobGrab->image();
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix);
            bool identityMatches = true;
            if (suffix == ".old.png") originalPixels = pixels;
            else if (suffix == ".outgoing.png") {
                identityMatches = !originalPixels.isNull() && pixels == originalPixels;
                std::fprintf(stderr, "view-motion frozen pixels equal original: %d\n", static_cast<int>(identityMatches));
            } else if (suffix == ".incoming.png") {
                identityMatches = !originalPixels.isNull() && pixels != originalPixels;
                originalPixels = QImage();
                std::fprintf(stderr, "view-motion incoming pixels differ from original: %d\n", static_cast<int>(identityMatches));
            }
            m_copyJobGrab.clear();
            if (!saved || !identityMatches) { QCoreApplication::exit(924); return; }
            stage = next;
            check();
        });
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers), release(QEvent::KeyRelease, code, modifiers);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto modeKey = [&](bool icons) {
        key(icons ? Qt::Key_1 : Qt::Key_2, Qt::ControlModifier);
        return view->property("mode").toString() == (icons ? "icons" : "list");
    };
    auto sources = [&]() {
        QString result;
        if (!QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, result)))
            fail("missing FolderModel selectedSourcesJson signature");
        return result;
    };
    auto inputNow = [&]() {
        selectedIndex = view->property("currentIndex").toInt() == 0 ? model->property("count").toInt() - 1 : 0;
        key(selectedIndex == 0 ? Qt::Key_Home : Qt::Key_End);
        if (view->property("currentIndex").toInt() != selectedIndex || model->property("selectedCount").toInt() != 1) {
            fail("navigation input was queued behind decorative motion"); return false;
        }
        selectedSources = sources();
        QString cursorUri;
        if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, cursorUri), Q_ARG(int, selectedIndex))) {
            fail("missing FolderModel rowUri signature"); return false;
        }
        const auto selected = QJsonDocument::fromJson(selectedSources.toUtf8()).array();
        if (selected.size() != 1 || selected.at(0).toObject().value("uri").toString() != cursorUri) {
            fail("immediate cursor and identity selection disagree"); return false;
        }
        return true;
    };
    auto* live = view->findChild<QQuickItem*>("viewLiveTexture");
    auto* outgoing = view->findChild<QQuickItem*>("viewOutgoingSnapshot");
    const int outgoingIndex = view->property("outgoingViewTexture").toInt();
    if (outgoing) {
        for (const auto* name : {"live", "sourceItem", "textureReady", "recursive"}) {
            if (!outgoing->property(name).isValid()) { fail("missing actual snapshot property"); return; }
        }
        const double alpha = outgoing->opacity();
        if (alpha != alpha || alpha < 0 || alpha > 1 || outgoing->isEnabled()
            || outgoing->property("live").toBool() || outgoing->property("recursive").toBool()
            || object(outgoing->property("sourceItem")) != surface || !outgoing->property("textureReady").toBool()) {
            fail("outgoing is not an inputless ready frozen texture"); return;
        }
        if (!live || !live->property("live").isValid() || !live->property("live").toBool()
            || object(live->property("sourceItem")) != surface || qAbs(live->opacity() - 1) > 0.001
            || live->isEnabled() || outgoing->z() <= live->z()) {
            fail("frozen/current source-over render ownership differs"); return;
        }
    }
    if (stage == 0) {
        if (!root->property("fontsReady").toBool() || model->property("busy").toBool() || frames == 0) {
            window->update(); return;
        }
        if (model->property("count").toInt() < 3) { fail("fixture needs at least three entries"); return; }
        if (view->property("mode").toString() != "list") { fail("fixture must start in List mode"); return; }
        if (!QMetaObject::invokeMethod(view, "focusContent")) { fail("missing actual focusContent action"); return; }
        stage = 1; barrier = frames; window->update(); return;
    }
    if (stage == 1) {
        if (frames <= barrier || !view->hasActiveFocus()) { window->update(); return; }
        if (!reduced && (!live || !live->property("textureReady").toBool())) { window->update(); return; }
        if (!inputNow()) return;
        if (captureFrames && !reduced) {
            stage = 10; barrier = frames; window->update(); return;
        }
        stage = 2;
        if (!modeKey(true)) { fail("physical Ctrl+1 did not change semantic mode immediately"); return; }
        return;
    }
    if (stage == 2) {
        if (reduced) {
            if (outgoing || live || outgoingIndex != -1 || animation->property("running").toBool()
                || object(slot0->property("item")) || object(slot1->property("item"))) {
                fail("reduced motion retained capture or animation"); return;
            }
            if (!inputNow()) return;
            stage = 3;
            for (bool icons : {false, true, false, true, false})
                if (!modeKey(icons)) { fail("reduced rapid mode request was deferred"); return; }
            barrier = frames; window->update(); return;
        }
        if (!outgoing || !live || outgoingIndex < 0) { fail("normal mode swapped without outgoing capture"); return; }
        const double alpha = outgoing->opacity();
        if (alpha <= 0 || alpha >= 1) return;
        if (captureFrames && !capturedFrames) {
            // Controlled renderer inspection only. The default acceptance path
            // never pauses; its timing and input checks remain natural motion.
            if (!animation->property("paused").isValid()
                || !QMetaObject::invokeMethod(animation, "pause") || !animation->property("paused").toBool()) {
                fail("actual standalone animation pause contract missing"); return;
            }
            std::fprintf(stderr, "view-motion CONTROLLED capture paused outgoingAlpha=%.5f; no natural timing claim\n", alpha);
            stage = 20;
            capture(outgoing, QStringLiteral(".outgoing.png"), 21); return;
        }
        witnessed = true;
        frozen = outgoing;
        if (!inputNow()) return;
        std::fprintf(stderr, "view-motion actual blend outgoing=%.5f incoming=%.5f frames=%llu\n",
            alpha, live->opacity(), static_cast<unsigned long long>(frames));
        stage = 3;
        // Each request follows the physical Shortcut path in one dispatch turn.
        // The snapshot must keep its current alpha, rather than restart or queue.
        for (bool icons : {false, true, false, true, false}) {
            const double before = outgoing->opacity();
            if (!modeKey(icons)) { fail("rapid physical mode request was deferred"); return; }
            ++bursts;
            if (view->findChild<QQuickItem*>("viewOutgoingSnapshot") != frozen
                || qAbs(outgoing->opacity() - before) > 0.001) {
                fail("rapid mode request replaced snapshot or reset visible alpha"); return;
            }
        }
        barrier = frames; window->update(); return;
    }
    if (stage == 10) {
        if (frames <= barrier) { window->update(); return; }
        capture(live, QStringLiteral(".old.png"), 11); return;
    }
    if (stage == 11) {
        stage = 2;
        if (!modeKey(true)) { fail("physical Ctrl+1 did not change semantic mode immediately"); return; }
        return;
    }
    if (stage == 21) {
        capture(live, QStringLiteral(".incoming.png"), 22); return;
    }
    if (stage == 22) {
        capture(window->contentItem(), QStringLiteral(".blend.png"), 23); return;
    }
    if (stage == 23) {
        if (!QMetaObject::invokeMethod(animation, "resume") || animation->property("paused").toBool()) {
            fail("actual standalone animation did not resume"); return;
        }
        capturedFrames = true;
        stage = 2;
        // Continue the same observed blend's input/burst/settle assertions.
        QTimer::singleShot(0, this, &SmokeProbe::check); return;
    }
    if (stage == 3) {
        if (frames <= barrier) { window->update(); return; }
        if (outgoingIndex >= 0 || animation->property("running").toBool()) return;
        if (!settledBarrier) { settledBarrier = true; barrier = frames; window->update(); return; }
        if (frames <= barrier) { window->update(); return; }
        if ((!reduced && !witnessed) || outgoing || frozen || view->property("mode").toString() != "list"
            || view->property("currentIndex").toInt() != selectedIndex || !view->hasActiveFocus()
            || QJsonDocument::fromJson(sources().toUtf8()) != QJsonDocument::fromJson(selectedSources.toUtf8())) {
            std::fprintf(stderr, "view-motion settled actual witnessed=%d outgoing=%d frozen=%d mode=%s cursor=%d expected=%d focus=%d sourcesMatch=%d slot0Active=%d slot1Active=%d\n",
                static_cast<int>(witnessed), static_cast<int>(outgoing != nullptr), static_cast<int>(!frozen.isNull()),
                qPrintable(view->property("mode").toString()), view->property("currentIndex").toInt(), selectedIndex,
                static_cast<int>(view->hasActiveFocus()),
                static_cast<int>(QJsonDocument::fromJson(sources().toUtf8()) == QJsonDocument::fromJson(selectedSources.toUtf8())),
                static_cast<int>(slot0->property("active").toBool()), static_cast<int>(slot1->property("active").toBool()));
            fail("settled last target, cursor, selection, focus or frozen cleanup differs"); return;
        }
        const int active = view->property("activeViewTexture").toInt();
        auto* inactiveSlot = active == 0 ? slot1 : slot0;
        if (inactiveSlot->property("active").toBool() || object(inactiveSlot->property("item"))) {
            fail("inactive frozen slot retained its render resource"); return;
        }
        if (!reduced && (!live || qAbs(live->opacity() - 1) > 0.001)) { fail("live texture did not settle"); return; }
        stage = 4; barrier = frames; window->update(); return;
    }
    if (stage == 4) {
        if (frames <= barrier) { window->update(); return; }
        stage = 5;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("settled view screenshot unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(923); return; }
            std::fprintf(stderr, "PASS: M06 actual frozen/live layers, immediate keys, rapid last target, selection/cursor/focus and capture cleanup\n");
            QCoreApplication::exit(0);
        });
    }
    return;
}
