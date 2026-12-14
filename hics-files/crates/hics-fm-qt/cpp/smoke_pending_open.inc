// Real root regression for a delayed click surviving a changing projection.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PENDING_OPEN") == 1) {
    static int stage = 0;
    static bool done = false;
    static bool dispatching = false;
    static QElapsedTimer elapsed;
    static QString home, child, snapshot, sortSource;
    if (!done) {
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        if (dispatching) { tick(); return; }
        QScopedValueRollback<bool> guard(dispatching, true);
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        auto fail = [&](const char* why) {
            std::fprintf(stderr, "pending-open: stage %d: %s\n", stage, why);
            QCoreApplication::exit(850);
        };
        if (!view) { fail("missing real view"); return; }
        const int interval = QGuiApplication::styleHints()->mouseDoubleClickInterval();
        auto pending = [&] { return view->property("pendingOpenRow").toInt(); };
        auto arm = [&](int index = 0, bool shouldArm = true) {
            if (!viewport) return false;
            QQuickItem* row = nullptr;
            if (!QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index)) || !row) return false;
            const auto p = row->mapToScene(QPointF(120, row->height()/2));
            static ulong stamp = 50000;
            stamp += static_cast<ulong>(interval + 100);
            QMouseEvent hover(QEvent::MouseMove, p, p, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QMouseEvent press(QEvent::MouseButtonPress, p, p, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, p, p, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            hover.setTimestamp(stamp++); press.setTimestamp(stamp++); release.setTimestamp(stamp++);
            QCoreApplication::sendEvent(window, &hover);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            elapsed.restart();
            return shouldArm ? pending() == index : pending() < 0;
        };
        auto unchanged = [&] {
            return m_clickActivations == 0 && model->property("location").toString() == home && pending() < 0;
        };
        if (stage == 0) {
            home = QDir::homePath(); child = home + "/folder";
            QFile marker(QFileInfo(home).dir().filePath("pending-open-fixture"));
            if (!home.startsWith("/var/tmp/dpfm/tmp/hics-fm-smoke-") || !marker.open(QIODevice::ReadOnly)
                || marker.readAll() != QByteArray("hics-pending-open-fixture\n")) {
                fail("refusing filesystem fixture outside private sandbox"); return;
            }
            QVariant enabled;
            if (!QMetaObject::invokeMethod(view, "setSingleClickOpen", Q_RETURN_ARG(QVariant, enabled), Q_ARG(QVariant, true)) || !enabled.toBool()
                || !connect(view, SIGNAL(activationRequested(int)), this, SLOT(click_activated(int)))) {
                fail("cannot configure or observe real click route"); return;
            }
            m_clickActivations = 0;
            if (!arm(1) || !arm(0)) { fail("second click did not replace target"); return; }
            QKeyEvent key(QEvent::KeyPress, Qt::Key_F9, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &key);
            if (!unchanged() || !arm(1)) { fail("key cancellation"); return; }
            const auto point = viewport->mapToScene(QPointF(120, 10));
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &move);
            if (!unchanged() || !arm(1)) { fail("leave cancellation"); return; }
            QWheelEvent wheel(point, point, QPoint(), QPoint(0,120), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            QCoreApplication::sendEvent(window, &wheel);
            if (!unchanged()) { fail("wheel cancellation"); return; }
            QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, sortSource), Q_ARG(int, 1));
            if (!arm(1)) { fail("click did not arm"); return; }
            stage = 1;
            QMetaObject::invokeMethod(model, "toggleSort");
        } else if (stage == 1) {
            if (elapsed.elapsed() < interval + 100 || model->property("sorting").toBool()) { tick(); return; }
            QString movedSource;
            QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, movedSource), Q_ARG(int, 1));
            if (!unchanged() || movedSource == sortSource) { fail("sort did not move the row or activated stale row"); return; }
            stage = 2;
            QMetaObject::invokeMethod(model, "toggleSort");
        } else if (stage == 2) {
            if (model->property("sorting").toBool()) { tick(); return; }
            if (!arm()) { fail("refresh case did not arm"); return; }
            if (!QMetaObject::invokeMethod(model, "rowSourceSnapshot", Q_RETURN_ARG(QString, snapshot), Q_ARG(int, 0)) || snapshot.isEmpty()) {
                fail("cannot capture fixture identity"); return;
            }
            const auto saved = QFileInfo(home).dir().filePath("pending-open-original");
            if (!QDir().rename(child, saved) || !QDir().mkdir(child)) { fail("cannot replace private fixture directory"); return; }
            QFile marker(child + "/replacement.txt");
            if (!marker.open(QIODevice::WriteOnly | QIODevice::NewOnly) || marker.write("replacement") != 11) { fail("cannot create replacement marker"); return; }
            marker.close();
            stage = 3;
            QMetaObject::invokeMethod(model, "refresh");
        } else if (stage == 3) {
            if (elapsed.elapsed() < interval + 100 || model->property("refreshing").toBool()) { tick(); return; }
            int oldRow = 0;
            if (!unchanged() || !QMetaObject::invokeMethod(model, "rowForSourceSnapshot", Q_RETURN_ARG(int, oldRow), Q_ARG(QString, snapshot)) || oldRow >= 0) {
                fail("refresh allowed replacement identity"); return;
            }
            if (!arm()) { fail("mode case did not arm"); return; }
            stage = 4;
            view->setProperty("mode", QStringLiteral("icons"));
        } else if (stage == 4) {
            if (elapsed.elapsed() < interval + 100) { tick(); return; }
            if (!unchanged()) { fail("mode switch activated stale row"); return; }
            stage = 5;
            view->setProperty("mode", QStringLiteral("list"));
        } else if (stage == 5) {
            if (!arm()) { tick(); return; }
            stage = 6;
            QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, child));
        } else if (stage == 6) {
            if (elapsed.elapsed() < interval + 100) { tick(); return; }
            if (m_clickActivations != 0 || pending() >= 0 || model->property("location").toString() != child) {
                fail("navigation activated a row in another model generation"); return;
            }
            stage = 7;
            QMetaObject::invokeMethod(model, "goBack");
        } else if (stage == 7) {
            if (model->property("location").toString() != home || model->property("count").toInt() != 3) { tick(); return; }
            if (!arm()) { fail("positive click did not arm"); return; }
            stage = 8;
        } else if (stage == 8) {
            if (elapsed.elapsed() < interval + 150) { tick(); return; }
            if (m_clickActivations != 1 || model->property("location").toString() != child || model->property("count").toInt() != 1 || pending() >= 0) {
                std::fprintf(stderr, "pending-open positive: activations=%d pending=%d location=%s expected=%s count=%d source=%s\n",
                    m_clickActivations, pending(), qPrintable(model->property("location").toString()), qPrintable(child),
                    model->property("count").toInt(), qPrintable(view->property("pendingOpenSource").toString()));
                fail("uncancelled identity-bound click did not open its directory exactly once"); return;
            }
            stage = 9;
            QMetaObject::invokeMethod(model, "goBack");
        } else if (stage == 9) {
            if (model->property("location").toString() != home || model->property("count").toInt() != 3) { tick(); return; }
            QVariant disabled;
            QMetaObject::invokeMethod(view, "setSingleClickOpen", Q_RETURN_ARG(QVariant, disabled), Q_ARG(QVariant, false));
            m_clickActivations = 0;
            if (disabled.toBool() || !arm(1, false) || view->property("currentIndex").toInt()!=1) {
                fail("disabled click did not move cursor without arming"); return;
            }
            stage = 10;
        } else {
            if (elapsed.elapsed() < interval + 150) { tick(); return; }
            if (!unchanged() || model->property("selectedCount").toInt()!=1) {
                fail("disabled click activated or lost selection"); return;
            }
            done = true;
            std::fprintf(stderr, "PASS: delayed opening cancels on sort, replacement refresh, mode and navigation; ordinary click still opens exactly once\n");
        }
        tick(); return;
    }
}
