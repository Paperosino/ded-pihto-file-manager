// Independent M03 interrupt acceptance. Include before generic listing gates: this
// probe owns its deadline and render readiness even while a view is being replaced.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_INTERRUPT") == 1) {
    static int stage = 0, phase = 0;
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
            || view->property("switching").toBool() || frames == 0) { window->update(); return; }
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
        key(Qt::Key_Escape);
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
        if (!reduced && !continuous(before, beforeScale)) { fail("reopen jumped from visible value"); return; }
        lastAlpha = menu->property("opacity").toDouble();
        return;
    }
    if (stage == 3) {
        if (!reduced && alpha < lastAlpha - 0.002) { fail("reopening opacity reversed or reset"); return; }
        lastAlpha = alpha;
        if (!menu->property("opened").toBool()) return;
        if (qAbs(alpha - 1) > 0.001 || qAbs(scale - 1) > 0.001) { fail("reopened menu failed final geometry"); return; }
        const QString target = phase % 2 == 0 ? QStringLiteral("icons") : QStringLiteral("list");
        stage = 4;
        if (!click(root->findChild<QQuickItem*>(("viewMode-" + target).toUtf8().constData()))) {
            fail("native mode action unavailable after interrupted popup"); return;
        }
        if (view->property("mode").toString() != target) { fail("native mode action deferred or targeted wrong view"); return; }
        return;
    }
    if (stage == 4) {
        if (menu->property("visible").toBool() || view->property("switching").toBool()) return;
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
