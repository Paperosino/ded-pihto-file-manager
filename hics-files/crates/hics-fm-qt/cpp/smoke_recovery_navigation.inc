// Real pointer navigation from an unchanged pending journal; no review or mutation.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RECOVERY_NAV") == 1) {
    struct RecoveryNavigation {
        int stage = 0;
        int scrollAttempts = 0;
        bool openCaptured = false;
        QElapsedTimer deadline;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static RecoveryNavigation navigation;
    if (navigation.stage < 6) {
        if (!navigation.deadline.isValid()) navigation.deadline.start();
        auto fail = [&](const char* why) {
            qWarning() << "recovery navigation" << navigation.stage << why;
            QCoreApplication::exit(850);
        };
        if (navigation.deadline.elapsed() > 10000) { fail("readiness deadline"); return; }
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        auto* dialog = root->findChild<QObject*>("recoveryDialog");
        auto* recovery = root->findChild<QObject*>("recoveryModel");
        if (!dialog || !recovery) { fail("missing recovery objects"); return; }
        std::function<QQuickItem*(QQuickItem*, const QString&)> find = [&](QQuickItem* parent, const QString& name) -> QQuickItem* {
            if (parent->objectName() == name) return parent;
            for (auto* child : parent->childItems()) if (auto* result = find(child, name)) return result;
            return nullptr;
        };
        auto click = [&](const QString& name) {
            auto* item = find(window->contentItem(), name);
            if (!item || !item->isVisible() || !item->isEnabled()) return false;
            const auto rectangle = item->mapRectToScene(item->boundingRect());
            const auto point = rectangle.center();
            if (name.startsWith("showRecovery")) {
                auto* scroll = root->findChild<QObject*>("recoveryScroll");
                auto* viewport = scroll ? qobject_cast<QQuickItem*>(scroll->property("contentItem").value<QObject*>()) : nullptr;
                if (!viewport) return false;
                if (viewport->property("moving").toBool() || viewport->property("flicking").toBool()) return false;
                const auto visible = viewport->mapRectToScene(viewport->boundingRect());
                if (!visible.contains(rectangle)) {
                    if (navigation.scrollAttempts++ < 8)
                        qWarning() << "recovery reveal" << navigation.stage << rectangle << visible << viewport->property("contentY") << viewport->property("contentHeight");
                    const QPointF at(visible.right() - 2, visible.center().y());
                    QMouseEvent move(QEvent::MouseMove, at, at, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
                    move.setTimestamp(navigation.deadline.elapsed() + 1);
                    QCoreApplication::sendEvent(window, &move);
                    const int delta = rectangle.bottom() > visible.bottom() ? -60 : 60;
                    QWheelEvent wheel(at, at, QPoint(0, delta), QPoint(0, delta * 2), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                    wheel.setTimestamp(navigation.deadline.elapsed() + 2);
                    QCoreApplication::sendEvent(window, &wheel);
                    return false;
                }
            }
            if (!QRectF(0, 0, window->width(), window->height()).contains(rectangle)) return false;
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
            return true;
        };
        auto canonical = [&] {
            QString uri;
            QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, uri), Q_ARG(QString, model->property("location").toString()));
            return uri;
        };
        if (navigation.stage == 0) {
            if (!click("recoveryButton")) { tick(); return; }
            navigation.stage = 1; tick(); return;
        }
        if (navigation.stage == 1 || navigation.stage == 4) {
            if (!dialog->property("opened").toBool() || recovery->property("busy").toBool()) { tick(); return; }
            if (!recovery->property("error").toString().isEmpty()) { fail("journal inspection error"); return; }
            if (navigation.stage == 1 && !navigation.openCaptured) {
                if (!navigation.grab) { navigation.grab = window->contentItem()->grabToImage(); tick(); return; }
                if (navigation.grab->image().isNull()) { tick(); return; }
                navigation.grab->saveToFile(m_output + ".recovery-open.png");
                navigation.grab.clear(); navigation.openCaptured = true;
            }
            if (!click(navigation.stage == 1 ? "showRecoveryDestination" : "showRecoverySource")) { tick(); return; }
            navigation.stage = navigation.stage == 1 ? 2 : 5; tick(); return;
        }
        if (navigation.stage == 2) {
            if (dialog->property("visible").toBool() || canonical() != qEnvironmentVariable("HICS_FM_TEST_RECOVERY_DIRECTORY")) { tick(); return; }
            if (model->property("count").toInt() != 1) { fail("wrong destination contents"); return; }
            navigation.grab = window->contentItem()->grabToImage();
            if (!navigation.grab) { fail("cannot capture actual destination"); return; }
            navigation.stage = 3; tick(); return;
        }
        if (navigation.stage == 3) {
            if (navigation.grab->image().isNull()) { tick(); return; }
            if (!navigation.grab->saveToFile(m_output + ".recovery-destination.png")) { fail("capture failed"); return; }
            navigation.grab.clear();
            if (!click("recoveryButton")) { tick(); return; }
            navigation.stage = 4; tick(); return;
        }
        if (dialog->property("visible").toBool() || canonical() != qEnvironmentVariable("HICS_FM_TEST_RECOVERY_HOME")) { tick(); return; }
        navigation.stage = 6;
        std::fprintf(stderr, "PASS recovery real pointer destination/source navigation, raw URI and unchanged pending journal\n");
        tick(); return;
    }
}
