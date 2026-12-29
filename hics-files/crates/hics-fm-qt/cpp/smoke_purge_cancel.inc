// Only exercise destructive controls in the private bwrap fixture.
if (const int mode = qEnvironmentVariableIntValue("HICS_FM_SMOKE_PURGE_CANCEL")) {
    auto* trash = root->findChild<QObject*>("trashModel");
    auto* panel = root->findChild<QObject*>("trashPanel");
    auto* confirm = root->findChild<QObject*>("trashEmptyConfirm");
    const auto fail = [&](const char* reason) {
        std::fprintf(stderr, "purge stage %d: %s\n", int(m_purgeStage), reason);
        qWarning() << "purge probe" << reason << m_purgeStage;
        finishSmoke(938);
    };
    if ((mode != 1 && mode != 2) || qEnvironmentVariable("XDG_DATA_HOME") != "/work/data"
        || QDir::homePath() != "/work/home" || !QFileInfo::exists("/hold.so")
        || !trash || !panel || !confirm) { fail("missing private fixture"); return; }
    const auto next = [this] { QTimer::singleShot(20, this, &SmokeProbe::check); };
    if (!window->isExposed() || model->property("busy").toBool()) { next(); return; }
    const auto click = [&](const char* name) {
        auto* button = root->findChild<QQuickItem*>(name);
        if (!button || !button->isVisible() || !button->isEnabled()) return false;
        const auto point = button->mapToScene(button->boundingRect().center());
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, window->mapToGlobal(point),
                              type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                              type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton,
                              Qt::NoModifier);
            QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    const bool active = trash->property("purgeActive").toBool();
    const bool cancelled = trash->property("purgeCancelled").toBool();
    const bool busy = trash->property("busy").toBool();
    const int count = trash->property("count").toInt();
    const int done = trash->property("purgeDone").toInt();
    const int total = trash->property("purgeTotal").toInt();
    auto* progress = root->findChild<QQuickItem*>("trashPurgeProgress");
    const auto progressMatches = [&] {
        return total == 3 && progress && progress->isVisible()
            && progress->property("text").toString().contains(QString::number(done))
            && progress->property("text").toString().contains("3");
    };
    static QElapsedTimer purgeClock;
    switch (m_purgeStage) {
    case 0:
        if (!click("trashButton")) break;
        ++m_purgeStage;
        break;
    case 1:
        if (!panel->property("opened").toBool() || busy || !count) break;
        if (count != 3 || !click("trashEmptyButton")) { fail("unexpected trash"); return; }
        ++m_purgeStage;
        break;
    case 2:
        if (!confirm->property("opened").toBool()) break;
        purgeClock = observeCancelFrame(root, "trashPurgeProgress", "trashPurgeStop", confirm);
        if (count != 3 || !click("trashEmptyConfirmButton")) { fail("confirm"); return; }
        ++m_purgeStage;
        break;
    case 3:
        if (purgeClock.elapsed() <= 200) break;
        if (!QFileInfo::exists("/work/blocked") || confirm->property("visible").toBool()) break;
        if (!busy || !active || cancelled || done != 0 || !progressMatches()
            || !window->grabWindow().save(m_output + ".progress.png")) {
            fail("unconfirmed deletion counted or no progress"); return;
        }
        ++m_purgeStage;
        if (mode == 1) {
            if (!click("trashPurgeStop")) { fail("stop unavailable"); return; }
            std::fprintf(stderr, "CANCEL_ACTION trash button\n");
        } else {
            for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent key(type, Qt::Key_Escape, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &key);
            }
            std::fprintf(stderr, "CANCEL_ACTION trash escape\n");
        }
        break;
    case 4:
        // Stop keeps the panel open. Escape rejects it and requests the same
        // cancellation. Reopen through the toolbar before releasing unlinkat.
        if (mode == 2) {
            if (panel->property("visible").toBool()) break;
            if (!active || !cancelled || QFileInfo::exists("/work/released")) {
                fail("Escape closed without cancelling"); return;
            }
            if (!click("trashButton")) break;
            ++m_purgeStage;
            break;
        }
        ++m_purgeStage;
        break;
    case 5: {
        if (mode == 2 && !panel->property("opened").toBool()) break;
        if (!active || !cancelled || !panel->property("opened").toBool()
            || QFileInfo::exists("/work/released")) { fail("cancellation"); return; }
        QFile release("/work/release");
        if (!release.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("release"); return; }
        ++m_purgeStage;
        break;
    }
    case 6:
        if (busy || active) break;
        if (count != 2 || !cancelled || done != 1 || !progressMatches()
            || !trash->property("error").toString().isEmpty() || !panel->property("opened").toBool()
            || !window->grabWindow().save(m_output)) { fail("partial result"); return; }
        std::fprintf(stderr, "PASS purge cancel after first pair\n");
        finishSmoke(0);
        return;
    default:
        fail("bad stage"); return;
    }
    next();
    return;
}
