// Real notice controls and active-pane navigation; private fixture only.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_NOTICE") == 1) {
    static int stage = 0, barrierStage = -1;
    static bool dispatching = false, connected = false, stressed = false;
    static quint64 frames = 0, barrier = 0;
    static ulong stamp = 910000;
    static QElapsedTimer lifetime;
    static QString sourceError, destination, primaryLocation;
    if (!lifetime.isValid()) lifetime.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(16, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "view-notice stage=%d: %s\n", stage, why);
        stage = -2; QCoreApplication::exit(895);
    };
    if (stage == -2) return;
    if (lifetime.elapsed() > 20000) { fail("20s deadline"); return; }
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    if (stage == -1) return; // One outstanding grab, shared SmokeProbe owner.
    if (stage == 12) {
        std::fprintf(stderr, "PASS: view-notice details and active-pane folder navigation\n");
        stage = -2; QCoreApplication::exit(0); return;
    }
    const QString home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../view-state-fixture")) {
        fail("private HOME and view-state-fixture marker required"); return;
    }
    auto object = [](const QVariant& value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* preferences = object(m_engine.rootContext()->contextProperty("hicsPreferences"));
    auto* notice = root->findChild<QQuickItem*>("viewStateNotice");
    auto* scroll = root->findChild<QQuickItem*>("viewStateNoticeScroll");
    auto* details = root->findChild<QQuickItem*>("viewStateNoticeDetails");
    auto* open = root->findChild<QQuickItem*>("viewStateNoticeOpenFolder");
    auto* panel = root->findChild<QQuickItem*>("viewStateNoticeDetailsPanel");
    auto* primary = root->findChild<QQuickItem*>("folderView");
    if (!preferences || !notice || !scroll || !details || !open || !panel || !primary) {
        fail("missing actual notice API graph"); return;
    }
    auto* flick = qobject_cast<QQuickItem*>(object(scroll->property("contentItem")));
    if (!flick || !flick->property("contentY").isValid() || !flick->property("moving").isValid()
        || !preferences->property("viewStateError").isValid() || !preferences->property("viewStateFolderUri").isValid()) {
        fail("missing ScrollView Flickable or preferences properties"); return;
    }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()) return;
    if (sourceError.isEmpty()) {
        sourceError = preferences->property("viewStateError").toString();
        destination = preferences->property("viewStateFolderUri").toString();
        primaryLocation = model->property("location").toString();
        if (sourceError.isEmpty() || destination.isEmpty()) { fail("fixture did not produce startup error and folder URI"); return; }
    }
    auto readyFrame = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frames; window->update(); return false; }
        if (frames <= barrier) { window->update(); return false; }
        return true;
    };
    if (!readyFrame()) return;
    if (!notice->isVisible() || notice->height() <= 0 || notice->height() > window->contentItem()->height()/2 + 1
        || primary->height() <= 0 || preferences->property("viewStateError").toString() != sourceError) {
        fail("notice lost source error, exceeds bound, or consumes folder view"); return;
    }
    auto rect = [](QQuickItem* item) { return item->mapRectToScene(QRectF(0, 0, item->width(), item->height())); };
    auto reachable = [&](QQuickItem* item, QQuickItem* viewport) {
        return item && item->isVisible() && item->isEnabled() && item->width() > 0 && item->height() > 0
            && QRectF(0, 0, window->width(), window->height()).contains(rect(item))
            && (!viewport || rect(viewport).adjusted(-0.5, -0.5, 0.5, 0.5).contains(rect(item)))
            && (!viewport || !viewport->property("moving").toBool());
    };
    auto wheelReveal = [&](QQuickItem* target, bool whole = true) {
        if (whole && reachable(target, flick)) return true;
        if (!whole && target->isVisible() && target->height() > 0 && !flick->property("moving").toBool()
            && rect(target).intersected(rect(flick)).height() >= qMin(target->height(), flick->height()/2)) return true;
        if (flick->property("moving").toBool()) return false;
        const QPointF p = flick->mapToScene(QPointF(flick->width()/2, flick->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(p)) { fail("scroll viewport outside window"); return false; }
        const int direction = rect(target).center().y() < rect(flick).top() ? 120 : -120;
        QMouseEvent hover(QEvent::MouseMove, p, p, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        hover.setTimestamp(++stamp); QCoreApplication::sendEvent(window, &hover);
        QWheelEvent event(p, window->mapToGlobal(p), QPoint(), QPoint(0, direction), Qt::NoButton,
            Qt::NoModifier, Qt::NoScrollPhase, false);
        stamp += 20; event.setTimestamp(stamp);
        QCoreApplication::sendEvent(window, &event);
        return false;
    };
    // A horizontally scrollable list can legitimately extend beyond the pane.
    // Keep whole-control checks for notice buttons, intersect only file rows.
    auto visibleRow = [&](QQuickItem* row, QQuickItem* viewport) {
        if (!row->isVisible() || !row->isEnabled() || viewport->property("moving").toBool()) return QRectF();
        auto bounds = rect(row).intersected(rect(viewport))
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = row->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) bounds = bounds.intersected(rect(parent));
        return bounds.width() >= 4 && bounds.height() >= 4 ? bounds : QRectF();
    };
    auto click = [&](QQuickItem* item, QQuickItem* viewport, bool button) {
        if (button && !reachable(item, viewport)) return false;
        const auto target = button ? rect(item) : visibleRow(item, viewport);
        if (target.isEmpty()) return false;
        const QPointF p = target.center();
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, p, p, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(++stamp); QCoreApplication::sendEvent(window, &event);
            if (button && type == QEvent::MouseButtonPress && !item->property("down").toBool()) {
                fail("native button did not receive pointer press"); return false;
            }
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers), release(QEvent::KeyRelease, code, modifiers);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto capture = [&](const QString& suffix, int next) {
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, suffix, next] {
            const bool ok = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix);
            m_copyJobGrab.clear();
            if (!ok) { stage = -2; QCoreApplication::exit(896); return; }
            stage = next;
        });
    };
    if (stage == 0) {
        if (!stressed && qEnvironmentVariableIntValue("HICS_FM_SMOKE_NOTICE_LARGE_TEXT") == 1) {
            stressed = true;
            for (const auto* name : {"viewStateNoticeTitle", "viewStateNoticeMessage", "viewStateNoticeOpenFolder",
                                    "viewStateNoticeDetails", "viewStateNoticeDetailsPanel"}) {
                auto* item = root->findChild<QQuickItem*>(name);
                if (!item || !item->property("font").isValid()) { fail("missing stress font target"); return; }
                QFont font = item->property("font").value<QFont>();
                if (font.pointSizeF() > 0) font.setPointSizeF(font.pointSizeF()*2);
                else if (font.pixelSize() > 0) font.setPixelSize(font.pixelSize()*2);
                else { fail("unresolved stress font"); return; }
                item->setProperty("font", font);
            }
            return; // Only named owners; inherited button labels are not scaled twice.
        }
        if (!readyFrame()) return;
        capture(".notice.png", 1); return;
    }
    if (stage == 1) {
        if (!wheelReveal(details) || !readyFrame()) return;
        stage = 2;
        if (!click(details, flick, true)) { fail("Details pointer target unreachable"); return; }
        return;
    }
    if (stage == 2) {
        if (!details->property("checked").toBool() || !panel->isVisible()) { fail("Details did not expand"); return; }
        if (panel->property("text").toString() != sourceError) { fail("details do not show source error"); return; }
        if (!wheelReveal(panel, false)) return;
        if (!readyFrame()) return;
        capture(".details.png", 3); return;
    }
    if (stage == 3) {
        if (!details->hasActiveFocus()) { fail("pointer Details did not retain actual keyboard focus"); return; }
        stage = 4; key(Qt::Key_Space); return;
    }
    if (stage == 4) {
        if (details->property("checked").toBool() || panel->isVisible()) { fail("Space did not close details"); return; }
        stage = 5; key(Qt::Key_Backtab, Qt::ShiftModifier); return;
    }
    if (stage == 5) {
        if (!open->hasActiveFocus()) { fail("Shift Tab did not reach Open folder"); return; }
        if (!reachable(open, flick) || !readyFrame()) return; // Observe focus reveal; do not invoke it.
        if (qEnvironmentVariableIntValue("HICS_FM_NOTICE_SPLIT") == 1) {
            stage = 6; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
        }
        stage = 9; return;
    }
    if (stage == 6) {
        auto* secondary = root->findChild<QQuickItem*>("folderViewSecondary");
        if (!root->property("splitOpen").toBool() || !secondary) return;
        auto* secondaryModel = object(secondary->property("activeDirectoryModel"));
        if (!secondaryModel || secondaryModel->property("busy").toBool() || !readyFrame()) return;
        auto* viewport = secondary->findChild<QQuickItem*>("listViewport");
        if (!viewport) viewport = secondary->findChild<QQuickItem*>("gridViewport");
        QQuickItem* row = nullptr;
        QString uri;
        if (!viewport || !QMetaObject::invokeMethod(secondaryModel, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, 0))
            || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0))) {
            fail("secondary visible row API unavailable"); return;
        }
        if (!row) return;
        if (row->property("entryUri").toString() != uri || uri.isEmpty()) { fail("pooled secondary delegate"); return; }
        if (visibleRow(row, viewport).isEmpty()) return;
        stage = 7;
        if (!click(row, viewport, false)) { fail("secondary row pointer unreachable"); return; }
        return;
    }
    if (stage == 7) {
        if (!root->property("secondaryActive").toBool()) { fail("secondary pointer did not activate pane"); return; }
        stage = 9; return;
    }
    if (stage == 9) {
        if (!wheelReveal(open) || !readyFrame()) return;
        stage = 10;
        if (!click(open, flick, true)) { fail("Open folder pointer unreachable"); return; }
        return;
    }
    if (stage == 10) {
        const bool split = qEnvironmentVariableIntValue("HICS_FM_NOTICE_SPLIT") == 1;
        auto* activeView = split ? root->findChild<QQuickItem*>("folderViewSecondary") : primary;
        auto* active = activeView ? object(activeView->property("activeDirectoryModel")) : nullptr;
        if (!active) { fail("active pane model unavailable"); return; }
        if (active->property("busy").toBool()) return;
        QString actual, expected;
        if (!QMetaObject::invokeMethod(active, "canonicalLocation", Q_RETURN_ARG(QString, actual), Q_ARG(QString, active->property("location").toString()))
            || !QMetaObject::invokeMethod(active, "canonicalLocation", Q_RETURN_ARG(QString, expected), Q_ARG(QString, destination))) {
            fail("canonicalLocation API unavailable"); return;
        }
        if (actual != expected) return;
        QString originalCanonical;
        if (!QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, originalCanonical), Q_ARG(QString, primaryLocation))) {
            fail("primary canonicalLocation unavailable"); return;
        }
        if (split && (!root->property("secondaryActive").toBool() || model->property("location").toString() != primaryLocation
            || originalCanonical != QUrl::fromLocalFile(home).toString(QUrl::FullyEncoded))) { fail("folder action changed primary HOME pane"); return; }
        bool found = false;
        for (int row = 0; row < active->property("count").toInt(); ++row) {
            QString uri;
            if (!QMetaObject::invokeMethod(active, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, row))) { fail("rowUri API unavailable"); return; }
            if (QUrl(uri).fileName() == "views.json") found = true;
        }
        if (!found) return;
        if (!readyFrame()) return;
        capture(".folder.png", split ? 13 : 12); return;
    }
    if (stage == 13) {
        auto* viewport = primary->findChild<QQuickItem*>("listViewport");
        if (!viewport) viewport = primary->findChild<QQuickItem*>("gridViewport");
        QQuickItem* row = nullptr;
        QString uri;
        if (!viewport || !QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, 0))
            || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0))) {
            fail("primary switchback row API unavailable"); return;
        }
        if (!row) return;
        if (uri.isEmpty() || row->property("entryUri").toString() != uri) { fail("pooled primary switchback row"); return; }
        if (visibleRow(row, viewport).isEmpty()) return;
        stage = 14;
        if (!click(row, viewport, false)) { fail("primary switchback pointer unreachable"); return; }
        return;
    }
    if (stage == 14) {
        if (root->property("secondaryActive").toBool() || !primary->hasActiveFocus()) {
            fail("primary click did not restore active pane"); return;
        }
        if (!wheelReveal(open)) return;
        stage = 15;
        if (!click(open, flick, true)) { fail("switchback Open folder unreachable"); return; }
        return;
    }
    if (stage == 15) {
        auto* secondary = root->findChild<QQuickItem*>("folderViewSecondary");
        auto* other = secondary ? object(secondary->property("activeDirectoryModel")) : nullptr;
        if (!other) { fail("switchback secondary model unavailable"); return; }
        if (model->property("busy").toBool() || other->property("busy").toBool()) return;
        QString expected, actual, otherActual;
        if (!QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, expected), Q_ARG(QString, destination))
            || !QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, actual), Q_ARG(QString, model->property("location").toString()))
            || !QMetaObject::invokeMethod(other, "canonicalLocation", Q_RETURN_ARG(QString, otherActual), Q_ARG(QString, other->property("location").toString()))) {
            fail("switchback canonicalLocation unavailable"); return;
        }
        if (actual != expected) return;
        if (root->property("secondaryActive").toBool() || otherActual != expected) { fail("switchback changed secondary pane"); return; }
        capture(".switchback.png", 12); return;
    }
    return;
}
