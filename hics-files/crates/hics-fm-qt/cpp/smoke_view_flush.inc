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
    const int width = header->property("sizeWidth").toInt();
    if (phase == "read") {
        if (width != 137) { fail("restarted UI did not restore saved width"); return; }
        done = true;
        std::fprintf(stderr, "PASS: view-flush read width=137 in new process\n");
        QCoreApplication::quit(); return;
    }
    if (phase != "write") { fail("unknown phase"); return; }
    if (width != 90) { fail("write fixture must start at default width90"); return; }
    const auto centre = handle->mapToScene(QPointF(handle->width()/2, handle->height()/2));
    QElapsedTimer elapsed;
    elapsed.start();
    done = true; // Input can synchronously re-enter check().
    auto send = [&](QEvent::Type type, QPointF point, Qt::MouseButtons buttons, ulong stamp) {
        QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
            buttons, Qt::NoModifier);
        event.setTimestamp(stamp);
        QCoreApplication::sendEvent(window, &event);
    };
    send(QEvent::MouseMove, centre, Qt::NoButton, 700000);
    send(QEvent::MouseButtonPress, centre, Qt::LeftButton, 700001);
    send(QEvent::MouseMove, centre + QPointF(47, 0), Qt::LeftButton, 700021);
    send(QEvent::MouseButtonRelease, centre + QPointF(47, 0), Qt::NoButton, 700022);
    if (header->property("sizeWidth").toInt() != 137) { fail("actual drag did not change width"); return; }
    if (elapsed.elapsed() >= 1000) { fail("fixture failed to exit before debounce"); return; }
    std::fprintf(stderr, "PASS: view-flush write width=137, quit requested %lldms after input\n", elapsed.elapsed());
    QCoreApplication::quit();
    return;
}
