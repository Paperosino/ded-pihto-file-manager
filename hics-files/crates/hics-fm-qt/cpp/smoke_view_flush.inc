// Exit immediately after actual header input; Python owns independent disk/restart proof.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEW_FLUSH")) {
    static bool done = false;
    if (done) return;
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "view-flush: %s\n", why);
        done = true;
        QCoreApplication::exit(892);
    };
    if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
        || !QFile::exists(QDir::homePath() + "/../view-state-fixture")) {
        fail("not a private fixture"); return;
    }
    auto* header = root->findChild<QQuickItem*>("listHeaderHost");
    auto* handle = header ? header->findChild<QQuickItem*>("sizeResizeHandle") : nullptr;
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("sorting").toBool() || !header || !handle || !handle->isVisible()
        || handle->width() <= 0) return;
    const auto phase = qEnvironmentVariable("HICS_FM_SMOKE_VIEW_FLUSH");
    auto* preferences = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    auto* notice = root->findChild<QQuickItem*>("viewStateNotice");
    const bool expectNotice = qEnvironmentVariableIntValue("HICS_FM_VIEW_EXPECT_NOTICE") == 1;
    const bool hasViewIssue = preferences && !preferences->property("viewStateError").toString().isEmpty();
    if (!preferences || !notice
        || hasViewIssue != expectNotice
        || notice->isVisible() != expectNotice) {
        fail("startup view error and visible notice differ from fixture"); return;
    }
    const int initial = qEnvironmentVariableIsSet("HICS_FM_VIEW_INITIAL_WIDTH")
        ? qEnvironmentVariableIntValue("HICS_FM_VIEW_INITIAL_WIDTH") : 90;
    const int target = qEnvironmentVariableIsSet("HICS_FM_VIEW_FINAL_WIDTH")
        ? qEnvironmentVariableIntValue("HICS_FM_VIEW_FINAL_WIDTH") : 137;
    if (initial < 48 || initial > 512 || target < 48 || target > 512) {
        fail("invalid fixture widths"); return;
    }
    const int width = header->property("sizeWidth").toInt();
    if (phase == "read") {
        if (width != target) { fail("restarted UI did not restore saved width"); return; }
        done = true;
        std::fprintf(stderr, "PASS: view-flush read width=%d in new process\n", target);
        QCoreApplication::quit(); return;
    }
    const bool timed = phase == "debounce";
    static int edits = 0;
    static QElapsedTimer lastEdit;
    if (timed) {
        const auto path = qEnvironmentVariable("XDG_CONFIG_HOME") + "/hics-fm/views.json";
        if (QFile::exists(path)) {
            if (edits != 2 || lastEdit.elapsed() < 1980 || width != target) {
                qWarning() << "publication" << edits << lastEdit.elapsed() << width << target;
                fail("publication before last edit plus two seconds"); return;
            }
            done = true;
            std::fprintf(stderr, "PASS: view-flush debounce width=%d elapsed=%lldms\n", target, lastEdit.elapsed());
            QCoreApplication::quit(); return;
        }
        if (edits && lastEdit.elapsed() > 5000) { fail("missing timed publication"); return; }
        if (edits == 2 || (edits == 1 && lastEdit.elapsed() < 600)) return;
    }
    if (!timed && phase != "write") { fail("unknown phase"); return; }
    const int middle = initial + (target - initial) / 2;
    const int next = timed && !edits ? middle : target;
    if (width != (edits ? middle : initial)) { fail("write fixture initial width differs"); return; }
    const auto centre = handle->mapToScene(QPointF(handle->width()/2, handle->height()/2));
    // At narrow widths the separator can be outside the clipped header.
    auto* viewport = root->findChild<QQuickItem*>("listViewport");
    if (!viewport) { fail("missing listing viewport"); return; }
    const auto bounds = viewport->mapRectToScene(viewport->boundingRect());
    if (viewport->property("moving").toBool()) return;
    // Fixture setup only. Keep both drags fully in view before starting the
    // timing measurement, independent of platform-specific wheel acceleration.
    if (centre.x() + qMax(0, target - width) >= bounds.right() - 6) {
        const auto offset = viewport->property("contentX").toDouble();
        const auto limit = viewport->property("contentWidth").toDouble() - viewport->width();
        const auto desired = qMin(limit, offset + centre.x() - bounds.center().x());
        if (desired <= offset || !viewport->setProperty("contentX", desired)) {
            fail("cannot reveal header separator"); return;
        }
        return;
    }
    QElapsedTimer elapsed;
    elapsed.start();
    done = true; // Input can synchronously re-enter check().
    auto send = [&](QEvent::Type type, QPointF point, Qt::MouseButtons buttons, ulong stamp) {
        QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
            buttons, Qt::NoModifier);
        event.setTimestamp(stamp + edits * 600);
        QCoreApplication::sendEvent(window, &event);
    };
    send(QEvent::MouseMove, centre, Qt::NoButton, 700000);
    send(QEvent::MouseButtonPress, centre, Qt::LeftButton, 700001);
    send(QEvent::MouseMove, centre + QPointF(next - width, 0), Qt::LeftButton, 700021);
    send(QEvent::MouseButtonRelease, centre + QPointF(next - width, 0), Qt::NoButton, 700022);
    if (header->property("sizeWidth").toInt() != next) {
        qWarning() << "resize" << edits << centre << bounds << width << next << header->property("sizeWidth");
        fail("actual drag did not change width"); return;
    }
    if (timed) {
        ++edits;
        lastEdit.start();
        done = false;
        return;
    }
    if (elapsed.elapsed() >= 1000) { fail("fixture failed to exit before debounce"); return; }
    std::fprintf(stderr, "PASS: view-flush write width=%d, quit requested %lldms after input\n", target, elapsed.elapsed());
    QCoreApplication::quit();
    return;
}
