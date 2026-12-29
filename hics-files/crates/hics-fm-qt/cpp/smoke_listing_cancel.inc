// Both cancellation fixtures run in SmokeProbe::check, one action per process.
// Arm the swap only after the GUI thread has seen both controls in this frame.
const auto observeCancelFrame = [window](QObject* scope, const char* statusName,
                                          const char* stopName, QObject* dialog = nullptr) {
    QElapsedTimer clock;
    clock.start();
    QObject::connect(window, &QQuickWindow::afterAnimating, scope,
                     [window, scope, statusName, stopName, dialog = QPointer<QObject>(dialog), clock] {
        if (scope->property("_cancelFrameArmed").toBool()
            || (dialog && dialog->property("visible").toBool())) return;
        const auto visible = [scope, window](const char* name) -> QQuickItem* {
            for (auto* item : scope->findChildren<QQuickItem*>(QString::fromLatin1(name)))
                if (item->isVisible() && item->window() == window && item->opacity() > 0
                    && item->width() > 0 && item->height() > 0
                    && window->contentItem()->boundingRect().contains(item->mapToScene(item->boundingRect().center())))
                    return item;
            return nullptr;
        };
        auto* status = visible(statusName);
        auto* stop = visible(stopName);
        if (!status || status->property("text").toString().isEmpty()
            || !stop || !stop->isEnabled()) return;
        scope->setProperty("_cancelFrameArmed", true);
        const auto ready = clock.nsecsElapsed();
        QObject::connect(window, &QQuickWindow::frameSwapped, scope, [clock, ready] {
            std::fprintf(stderr, "UX003 ready_ns=%lld frame_ns=%lld\n",
                         static_cast<long long>(ready), static_cast<long long>(clock.nsecsElapsed()));
        }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
    });
    return clock;
};
// REQ-UX-003: wait for the intercepted worker, never synthesize model state.
if (const int scenario = qEnvironmentVariableIntValue("HICS_FM_SMOKE_LISTING_CANCEL")) {
    // 6..9 cover Ctrl+Shift+R. 11..14 and 21..24 repeat the ordinary cases on
    // opposite sides, dispatching F5 before an actual async sort completes.
    const int side = scenario / 10;
    const int mode = scenario % 10;
    const auto next = [this] { QTimer::singleShot(16, this, &SmokeProbe::check); };
    auto* view = root->findChild<QQuickItem*>("folderView");
    const auto key = [window](int code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent event(type, code, mods);
            QCoreApplication::sendEvent(window, &event);
        }
    };
    if (side) {
        if (side > 2 || side < 1 || mode < 1 || mode > 4) { finishSmoke(937); return; }
        if (!root->property("_splitRequested").toBool()) {
            if (!view || !view->hasActiveFocus() || !window->isExposed()
                || model->property("busy").toBool() || model->property("count").toInt() != 3) {
                next(); return;
            }
            root->setProperty("_splitRequested", true);
            key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
            next(); return;
        }
        auto* right = root->findChild<QQuickItem*>("folderViewSecondary");
        if (!view || !right || !view->isVisible() || !right->isVisible()
            || !root->property("splitOpen").toBool()) {
            if (m_listingStage) { finishSmoke(937); return; }
            next(); return;
        }
        auto* peer = side == 1 ? right : view;
        if (side == 2) view = right;
        model = view->property("activeDirectoryModel").value<QObject*>();
        auto* other = qobject_cast<QAbstractItemModel*>(peer->property("activeDirectoryModel").value<QObject*>());
        if (!model || !other || model == other) { finishSmoke(937); return; }
        if (!m_listingStage && !root->property("_splitObserved").toBool()) {
            if (other->rowCount() != 3 || other->property("busy").toBool()
                || other->property("refreshing").toBool() || other->property("sorting").toBool()
                || model->property("busy").toBool() || model->property("refreshing").toBool()) {
                next(); return;
            }
            if (side == 1 && right->hasActiveFocus() && !root->property("_switchRequested").toBool()) {
                root->setProperty("_switchRequested", true);
                key(Qt::Key_F6, Qt::ShiftModifier);
                next(); return;
            }
            if (!view->hasActiveFocus()) { next(); return; }
            root->setProperty("_splitObserved", true);
            peer->setProperty("_peerCursor", peer->property("currentIndex"));
            peer->setProperty("_peerSelection", peer->property("selectionCount"));
            other->setProperty("_peerObserved", true);
            const auto changed = [peer] { peer->setProperty("_peerChanged", true); };
            connect(other, &QAbstractItemModel::modelReset, peer, changed);
            connect(other, &QAbstractItemModel::rowsRemoved, peer, changed);
            connect(other, &QAbstractItemModel::rowsInserted, peer, changed);
        }
        QStringList names;
        for (int i = 0; i < other->rowCount(); ++i)
            names << other->data(other->index(i, 0), other->roleNames().key("entryUri", -1)).toString();
        if (!peer->property("_peerNames").isValid()) peer->setProperty("_peerNames", names);
        if (!other->property("_peerObserved").toBool() || peer->property("_peerChanged").toBool()
            || peer->property("_peerCursor") != peer->property("currentIndex")
            || peer->property("_peerSelection") != peer->property("selectionCount")
            || peer->property("_peerNames").toStringList() != names || names.size() != 3
            || other->property("location").toString() != "/work/home"
            || other->property("busy").toBool() || other->property("refreshing").toBool()
            || root->property("secondaryActive").toBool() != (side == 2)) {
            qWarning() << "cancel changed adjacent pane" << side << m_listingStage;
            finishSmoke(937); return;
        }
    }
    auto* rows = qobject_cast<QAbstractItemModel*>(model);
    const auto failure = model->property("listingFailure").toString();
    const auto location = model->property("location").toString();
    const bool active = model->property("listingActive").toBool();
    const bool busy = model->property("busy").toBool();
    const auto fail = [&](const char* reason) {
        std::fprintf(stderr, "listing stage %d: %s (%s, %s, active=%d busy=%d)\n", int(m_listingStage), reason, qPrintable(location), qPrintable(failure), active, busy);
        qWarning() << "listing cancellation" << reason << m_listingStage << location << failure
                   << active << busy << model->property("count");
        finishSmoke(937);
    };
    if (!view || !rows || !window->isExposed()) { next(); return; }
    const auto visible = [&](const char* name) -> QQuickItem* {
        for (auto* item : view->findChildren<QQuickItem*>(QString::fromLatin1(name)))
            if (item->isVisible() && item->width() > 0 && item->height() > 0)
                return item;
        return nullptr;
    };
    const auto click = [&](QQuickItem* button) {
        const auto point = button->mapToScene(button->boundingRect().center());
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, window->mapToGlobal(point),
                              type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                              type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton,
                              Qt::NoModifier);
            QCoreApplication::sendEvent(window, &event);
            if (type == QEvent::MouseButtonPress && !button->property("pressed").toBool())
                qWarning() << "missed press" << button << point << window->mouseGrabberItem();
        }
    };
    const auto uriAt = [&](int row) {
        return rows->data(rows->index(row, 0), rows->roleNames().key("entryUri", -1)).toString();
    };
    auto* panel = visible("listingProgress");
    auto* retry = visible("emptyStatePrimary");
    const bool automatic = mode == 5;
    const auto expectedFailure = automatic ? QStringLiteral("timeout") : QStringLiteral("cancelled");
    const bool hard = mode >= 6 && mode <= 9;
    const bool manual = mode == 3 || mode == 4 || hard;
    const int selected = mode >= 8 ? 1 : 0;
    const auto selectionMatches = [&] {
        const int role = rows->roleNames().key("isSelected", -1);
        bool viewOk = false, modelOk = false;
        if (role < 0 || view->property("selectionCount").toInt(&viewOk) != selected
            || model->property("selectedCount").toInt(&modelOk) != selected
            || !viewOk || !modelOk) return false;
        for (int i = 0; i < rows->rowCount(); ++i) {
            const bool expected = selected && uriAt(i).endsWith("/folder");
            const auto actual = rows->index(i, 0).data(role);
            if (!actual.isValid() || actual.toBool() != expected) return false;
        }
        return true;
    };
    const auto spaceReady = [&] {
        bool ok = false;
        model->property("volumeFreeBytes").toString().toULongLong(&ok);
        return ok;
    };
    const auto hardRefresh = [&] {
        key(Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
        // F5 also starts a scan, but only a hard refresh synchronously
        // clears the space value before the worker queues its new sample.
        return model->property("manualRefreshActive").toBool()
            && model->property("refreshing").toBool()
            && model->property("volumeFreeBytes").toString().isEmpty();
    };
    const bool updating = model->property("manualRefreshActive").toBool();
    const bool refreshing = model->property("refreshing").toBool();
    if (manual && m_listingStage != 0) {
        if (hard && !selectionMatches()) { fail("hard refresh lost selection"); return; }
        if (hard && m_listingStage < 7 && m_watchApplied != 0) {
            fail("hard refresh applied cancelled scan"); return;
        }
        const auto snapshot = view->property("_smokeF5Snapshot").toStringList();
        if (snapshot.size() != 3 || rows->rowCount() != 3 || busy || active || retry
            || !failure.isEmpty() || !model->property("error").toString().isEmpty()
            || view->property("_smokeF5Changed").toBool()
            || snapshot != QStringList{uriAt(0), uriAt(1), uriAt(2)}) {
            fail("manual refresh discarded the previous snapshot"); return;
        }
    }
    switch (m_listingStage) {
    case 0: {
        if (busy || model->property("sorting").toBool() || rows->rowCount() != 3) break;
        if (panel || (mode != 1 && mode != 2 && !manual && !automatic)) { fail("unexpected initial panel or mode"); return; }
        if (manual && refreshing) break;
        if (hard && !spaceReady()) break;
        int folder = 0;
        while (folder < rows->rowCount() && !uriAt(folder).endsWith("/folder")) ++folder;
        if (folder == rows->rowCount()) { fail("missing fixture"); return; }
        connect(window, &QQuickWindow::frameSwapped, this, [this] { ++m_listingFrames; },
                Qt::QueuedConnection);
        view->setProperty("currentIndex", folder);
        view->forceActiveFocus();
        if (hard) {
            if (view->property("selectionCount").toInt())
                key(Qt::Key_Space, Qt::ControlModifier | Qt::ShiftModifier);
            if (selected) key(Qt::Key_Space, Qt::ControlModifier);
            if (!selectionMatches()) { fail("hard refresh initial selection"); return; }
            if (!connect(model, SIGNAL(refreshApplied()), this, SLOT(watch_applied()))) {
                fail("missing refreshApplied"); return;
            }
        }
        if (manual) {
            const QStringList snapshot{uriAt(0), uriAt(1), uriAt(2)};
            if (!snapshot.contains("file:///work/home/file2.txt")
                || !snapshot.contains("file:///work/home/file10.txt")) {
                fail("missing manual refresh fixture"); return;
            }
            view->setProperty("_smokeF5Snapshot", snapshot);
            const auto changed = [view] { view->setProperty("_smokeF5Changed", true); };
            connect(rows, &QAbstractItemModel::modelReset, view, changed);
            connect(rows, &QAbstractItemModel::rowsRemoved, view, changed);
            connect(rows, &QAbstractItemModel::rowsInserted, view, changed);
            QFile armed("/work/armed");
            if (!armed.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("arm manual refresh"); return; }
        }
        if (side && manual) {
            // Reapply the same order so any later change to the snapshot is a failure.
            if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, model->property("sortField").toInt()),
                                           Q_ARG(bool, model->property("sortDescending").toBool()))
                || !model->property("sorting").toBool()) { fail("missing sort barrier"); return; }
        }
        m_listingClock = observeCancelFrame(view, "listingProgressText", "cancelListingButton");
        ++m_listingStage;
        if (hard) {
            if (!hardRefresh()) { fail("Ctrl+Shift+R did not invalidate space"); return; }
        } else {
            key(manual ? Qt::Key_F5 : Qt::Key_Return);
        }
        if (side && manual) {
            if (!model->property("sorting").toBool() || model->property("refreshing").toBool()
                || model->property("manualRefreshActive").toBool()) { fail("F5 not deferred"); return; }
            std::fprintf(stderr, "DEFERRED F5 during sort pane=%d\n", side);
        }
        break;
    }
    case 1: {
        if (panel && m_listingClock.elapsed() < 175) { fail("early progress"); return; }
        if (!QFileInfo::exists("/work/blocked") || !panel) {
            if (m_listingClock.elapsed() > 2500) { fail("no blocked progress"); return; }
            break;
        }
        if (m_listingClock.elapsed() <= 200) break;
        if (hard && !spaceReady()) {
            if (m_listingClock.elapsed() > 2500) { fail("hard refresh space missing"); return; }
            break;
        }
        // Visibility can precede polish and hit testing of the newly revealed strip.
        if (!panel->property("_probeFrame").isValid()) {
            panel->setProperty("_probeFrame", m_listingFrames);
            window->update();
            break;
        }
        if (m_listingFrames <= panel->property("_probeFrame").toInt()) {
            if (m_listingClock.elapsed() > 2500) { fail("no progress frame"); return; }
            break;
        }
        auto* cancel = visible("cancelListingButton");
        auto* label = visible("listingProgressText");
        const auto text = label ? label->property("text").toString() : QString();
        const bool valid = manual
            ? updating && refreshing && text == QStringLiteral("Refreshing folder…")
            : active && busy && location.endsWith("/folder") && text.contains(QString::number(rows->rowCount()));
        if (!valid || !cancel || !cancel->isEnabled()
            || !window->grabWindow().save(m_output + ".loading.png")) {
            fail("progress contents"); return;
        }
        qInfo() << "listing progress ms" << m_listingClock.elapsed();
        ++m_listingStage;
        if (automatic) {
            std::fprintf(stderr, "CANCEL_ACTION listing timeout\n");
            view->setProperty("_lastListingTick", m_listingClock.elapsed());
            break;
        }
        m_listingClock.restart();
        const char* operation = hard ? "hard-refresh" : (manual ? "refresh" : "listing");
        if (mode == 1 || mode == 3 || mode == 6 || mode == 8) {
            click(cancel);
            std::fprintf(stderr, "CANCEL_ACTION %s button\n", operation);
        } else {
            key(Qt::Key_Escape);
            std::fprintf(stderr, "CANCEL_ACTION %s escape\n", operation);
        }
        break;
    }
    case 2: {
        if (automatic) {
            const auto elapsed = m_listingClock.elapsed();
            const auto gap = elapsed - view->property("_lastListingTick").toLongLong();
            view->setProperty("_lastListingTick", elapsed);
            if (gap > 1000 || elapsed > 6500) {
                qWarning() << "deadline ms" << elapsed << "event gap" << gap << "panel" << panel
                           << "reason" << visible("emptyStateReason") << "retry" << retry
                           << "updating" << updating << "refreshing" << refreshing << model->property("error");
                window->grabWindow().save(m_output + ".failure.png");
                fail("timeout or GUI heartbeat overdue"); return;
            }
            if (active || busy || panel || updating || refreshing) break;
            auto* reason = visible("emptyStateReason");
            if (!reason || !retry || !retry->isEnabled()) break;
            // FIRST_BATCH is five seconds. The worker's ten-second read limit is too late here.
            if (elapsed < 4900 || reason->property("text").toString() != QCoreApplication::translate(
                    "FolderPlaceholder", "The folder did not respond in time. Retry or go to the parent folder.")) {
                qWarning() << "elapsed" << elapsed << reason->property("text");
                fail("early timeout or missing explanation"); return;
            }
            qInfo() << "listing automatic timeout ms" << elapsed;
        } else if (m_listingClock.elapsed() > 1000) { fail("cancel did not release GUI"); return; }
        if (active || busy || panel || updating || refreshing) break;
        if (!manual && (!retry || !retry->isEnabled())) break;
        if ((!manual && (failure != expectedFailure || rows->rowCount() || !location.endsWith("/folder")))
            || QFileInfo::exists("/work/released")
            || !window->grabWindow().save(m_output + ".cancelled.png")) {
            fail("missing cancelled state before release"); return;
        }
        QFile release("/work/release");
        if (!release.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("release"); return; }
        ++m_listingStage;
        break;
    }
    case 3:
        if (!QFileInfo::exists("/work/released")) break;
        m_listingClock.restart();
        m_listingFrames = 0;
        ++m_listingStage;
        break;
    case 4:
        if (manual) {
            if (panel || refreshing || updating) { fail("stale manual refresh worker"); return; }
            if (m_listingFrames < 2) { window->update(); break; }
            if (m_listingClock.elapsed() < 500) break;
            if (!window->grabWindow().save(m_output)) { fail("manual refresh screenshot"); return; }
            if (hard)
                std::fprintf(stderr, "PASS hard refresh cancel retained snapshot selected=%d\n", selected);
            else
                std::fprintf(stderr, "PASS F5 cancel retained snapshot\n");
            QFile arm("/work/retry-armed");
            if (!arm.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("arm retry"); return; }
            m_listingStage = 6;
            m_listingClock.restart();
            if (hard) {
                if (!spaceReady() || !hardRefresh()) { fail("hard retry did not invalidate space"); return; }
            } else {
                key(Qt::Key_F5);
            }
            break;
        }
        if (busy || active || panel || rows->rowCount() || failure != expectedFailure || !retry
            || !retry->isEnabled() || !location.endsWith("/folder")) {
            fail("stale worker replaced cancellation"); return;
        }
        if (m_listingFrames < 2) { window->update(); break; }
        ++m_listingStage;
        click(retry);
        break;
    case 5:
        if (active || busy || model->property("sorting").toBool() || rows->rowCount() != 1) break;
        if (panel || retry || !failure.isEmpty() || !model->property("error").toString().isEmpty()
            || !uriAt(0).endsWith("/folder/child.txt") || !window->grabWindow().save(m_output)) {
            fail("retry did not publish the fixture"); return;
        }
        std::fprintf(stderr, "%s\n", automatic ? "PASS listing timeout and retry" : "PASS listing cancel and retry");
        if (side) std::fprintf(stderr, "PASS isolated pane=%d mode=%d\n", side, mode);
        finishSmoke(0);
        return;
    case 6: {
        if (m_listingClock.elapsed() > 2500) { fail("manual retry did not read directory"); return; }
        if (!QFileInfo::exists("/work/retry-blocked")) break;
        if (!refreshing || !updating || QFileInfo::exists("/work/retry-released")) {
            fail("second read is not a manual refresh"); return;
        }
        QFile release("/work/retry-release");
        if (!release.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("release retry"); return; }
        ++m_listingStage;
        break;
    }
    case 7:
        if (m_listingClock.elapsed() > 5000) { fail("manual retry did not settle"); return; }
        if (refreshing || updating || panel || model->property("sorting").toBool()) break;
        if (!QFileInfo::exists("/work/retry-released")) { fail("premature manual retry completion"); return; }
        if (hard) {
            if (!spaceReady()) break;
            if (m_watchApplied != 1) { fail("expected one hard refresh publication"); return; }
            std::fprintf(stderr, "PASS hard refresh retry applied once selected=%d\n", selected);
        } else {
            std::fprintf(stderr, "PASS F5 retry read after cancellation\n");
        }
        if (side) std::fprintf(stderr, "PASS isolated pane=%d mode=%d\n", side, mode);
        finishSmoke(0);
        return;
    default:
        fail("bad stage"); return;
    }
    next();
    return;
}
