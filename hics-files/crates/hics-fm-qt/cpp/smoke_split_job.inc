// VIS-070 partial: controlled same-stack pending GUI completion, not a claim that
// the worker syscall is still running. Include before generic readiness returns.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_JOB") == 1) {
    struct SplitJobProbe {
        int stage = 0, frameStage = -1, reportedStage = -1;
        qint64 nextDiagnostic = 0;
        bool connected = false, dispatching = false;
        quint64 frames = 0, barrier = 0;
        ulong stamp = 1700000;
        QElapsedTimer deadline;
        QPointer<QObject> primary, secondary, owner, model, kept;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static SplitJobProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frames; }, Qt::QueuedConnection);
    }
    QTimer::singleShot(20, this, &SmokeProbe::check);
    if (p.dispatching) return;
    QScopedValueRollback<bool> guard(p.dispatching, true);
    auto fail = [&](const char* why) {
        qWarning() << "split-job stage" << p.stage << why << "elapsed" << p.deadline.elapsed();
        p.stage = -1; QCoreApplication::exit(898);
    };
    if (p.stage < 0) return;
    auto object = [](QObject* owner, const char* name) -> QObject* {
        return owner ? owner->findChild<QObject*>(QString::fromLatin1(name)) : nullptr;
    };
    auto ref = [](QObject* owner, const char* name) -> QObject* {
        if (!owner) return nullptr;
        const auto v = owner->property(name);
        if (auto* result = v.value<QObject*>()) return result;
        return v.canConvert<QJSValue>() ? v.value<QJSValue>().toQObject() : nullptr;
    };
    auto frame = [&] {
        if (p.frameStage != p.stage) { p.frameStage = p.stage; p.barrier = p.frames; window->update(); return false; }
        if (p.frames <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers mods = Qt::NoModifier, QString text = {}) {
        QKeyEvent down(QEvent::KeyPress, code, mods, text), up(QEvent::KeyRelease, code, mods, text);
        QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
    };
    auto navigate = [&](const QString& path) {
        key(Qt::Key_L, Qt::ControlModifier); key(Qt::Key_A, Qt::ControlModifier);
        for (const auto ch : path) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
        key(Qt::Key_Return);
    };
    auto click = [&](QObject* target) {
        auto* item = qobject_cast<QQuickItem*>(target);
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto r = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* a = item->parentItem(); a; a = a->parentItem())
            if (a->clip()) r = r.intersected(a->mapRectToScene(a->boundingRect()));
        if (r.isEmpty()) return false;
        const auto point = r.center();
        for (auto event : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent e(event, point, point, event == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                event == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            e.setTimestamp(++p.stamp); QCoreApplication::sendEvent(window, &e);
        }
        return true;
    };
    auto idle = [&](QObject* view) {
        auto* model = ref(view, "activeDirectoryModel");
        return model && !model->property("busy").toBool() && !model->property("sorting").toBool()
            && !model->property("refreshing").toBool();
    };
    auto ready = [&](QObject* view, const QString& path) {
        if (!view || !idle(view)) return false;
        const auto location = view->property("activeLocation").toString();
        return location == path || location == QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded);
    };
    const auto home = QDir::homePath();
    const bool primaryOwner = qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_JOB_PRIMARY") == 1;
    const bool sourceSwap = qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRASH_SOURCE_SWAP") == 1;
    auto* primary = object(root, "folderView");
    auto* secondary = ref(ref(object(root, "secondaryPanelLoader"), "item"), "fileView");
    auto* active = ref(root, "activeFileView");
    // Bounded periodic diagnostics plus stage transitions, before readiness returns.
    if (p.reportedStage != p.stage || p.deadline.elapsed() >= p.nextDiagnostic) {
        p.reportedStage = p.stage; p.nextDiagnostic = p.deadline.elapsed() + 5000;
        auto describe = [&](QObject* view) {
            auto* model = ref(view, "activeDirectoryModel");
            return QStringLiteral("location=%1 busy=%2 sorting=%3 refreshing=%4 trashing=%5")
                .arg(view ? view->property("activeLocation").toString() : QStringLiteral("<no-view>"))
                .arg(model ? model->property("busy").toInt() : -1)
                .arg(model ? model->property("sorting").toInt() : -1)
                .arg(model ? model->property("refreshing").toInt() : -1)
                .arg(model ? model->property("trashing").toInt() : -1);
        };
        auto* address = object(root, "addressField");
        qWarning() << "split-job diagnostic stage" << p.stage << "elapsed" << p.deadline.elapsed()
                   << "primary" << describe(primary) << "secondary" << describe(secondary)
                   << "active" << active << "focus" << window->activeFocusItem()
                   << "address" << (address ? address->property("text") : QVariant())
                   << "split" << root->property("splitOpen") << "fonts" << root->property("fontsReady");
    }
    if (p.deadline.elapsed() > 25000) { fail("own readiness deadline"); return; }
    if (p.stage == 0) {
        if (!primary || !idle(primary) || !root->property("fontsReady").toBool()) return;
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../split-job-fixture")) { fail("private fixture required"); return; }
        p.primary = primary; p.stage = 1; navigate(home + "/primary"); return;
    }
    if (p.stage == 1) {
        if (!ready(primary, home + "/primary") || !frame()) return;
        p.stage = 2; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
    }
    if (p.stage == 2) {
        if (!secondary || !idle(secondary) || !root->property("splitOpen").toBool() || active != secondary || !frame()) return;
        p.secondary = secondary; p.stage = 3; navigate(home + "/secondary"); return;
    }
    if (p.stage == 3) {
        if (!ready(secondary, home + "/secondary") || !frame()) return;
        p.owner = primaryOwner ? primary : secondary;
        p.kept = primaryOwner ? secondary : primary;
        p.model = ref(p.owner, "activeDirectoryModel");
        if (!click(object(p.owner, "viewBackground"))) { fail("owner activation unavailable"); return; }
        key(Qt::Key_Home); p.stage = 4; return;
    }
    if (p.stage == 4) {
        if (active != p.owner || !frame()) return;
        QString uri;
        if (!p.model || !QMetaObject::invokeMethod(p.model, "rowUri", Q_RETURN_ARG(QString, uri),
                Q_ARG(int, p.owner->property("currentIndex").toInt()))) { fail("selected source URI unavailable"); return; }
        const auto source = home + (primaryOwner ? "/primary/bundle" : "/secondary/bundle");
        if (p.owner->property("selectionCount").toInt() != 1 || QUrl(uri).toLocalFile() != source
            || p.model->property("trashing").toBool()) { fail("exact selected source precondition"); return; }
        // No event-loop yield between start and hide: the backend may finish, but
        // its queued GUI completion cannot yet run. No delays or oversized data.
        if (sourceSwap) {
            // Controlled namespace replacement before Delete, without delivering
            // watcher events: the selected model still names the original inode.
            if (!QDir().rename(source, source + ".saved") || !QDir().mkdir(source)) {
                fail("controlled source swap failed"); return;
            }
            QFile replacement(source + "/replacement.txt");
            if (!replacement.open(QIODevice::WriteOnly | QIODevice::NewOnly)
                || replacement.write("replacement must stay\n") != 22) {
                fail("controlled replacement write failed"); return;
            }
            replacement.close();
        }
        key(Qt::Key_Delete);
        if (!p.model->property("trashing").toBool() || p.model->property("trashTotal").toInt() != 1) { fail("actual Delete did not start pending owner job"); return; }
        if (!click(object(p.kept, "viewBackground")) || ref(root, "activeFileView") != p.kept
            || !click(object(root, "splitPanelButton"))) { fail("physical keep-other input unavailable"); return; }
        auto* hidden = qobject_cast<QQuickItem*>(p.owner.data());
        if (root->property("splitOpen").toBool() || !hidden || hidden->isVisible() || hidden->isEnabled()
            || !p.model->property("trashing").toBool() || ref(p.owner, "activeDirectoryModel") != p.model) {
            fail("owner was not retained and hidden while GUI completion pending"); return;
        }
        std::fprintf(stderr, "split-job witnessed pending GUI completion at physical hide owner=%s\n", primaryOwner ? "primary" : "secondary");
        p.stage = 5; return;
    }
    if (p.stage == 5) {
        if (!p.primary || !p.secondary || primary != p.primary || secondary != p.secondary || !p.owner || !p.model
            || ref(p.owner, "activeDirectoryModel") != p.model || active != p.kept) { fail("pending job owner identity lost"); return; }
        if (p.model->property("trashing").toBool()) return;
        if (sourceSwap) {
            if (p.model->property("trashDone").toInt() != 0 || p.model->property("trashError").toString().isEmpty()) {
                fail("source replacement was not refused"); return;
            }
        } else if (p.model->property("trashDone").toInt() != 1 || !p.model->property("trashError").toString().isEmpty()) { fail("hidden owner job completion failed"); return; }
        auto* hidden = qobject_cast<QQuickItem*>(p.owner.data());
        if (!hidden || hidden->isVisible() || hidden->isEnabled() || !frame()) return;
        if (!p.grab) { p.grab = window->contentItem()->grabToImage(); return; }
        if (p.grab->image().isNull()) return;
        if (!p.grab->saveToFile(m_output)) { fail("capture failed"); return; }
        if (sourceSwap) std::fprintf(stderr, "PASS controlled trash source swap refused owner=%s\n", primaryOwner ? "primary" : "secondary");
        std::fprintf(stderr, "PASS split-job: actual Delete; physical keep-other; retained hidden owner completes pending GUI job (owner=%s). LIMIT: controlled same-stack GUI completion; no worker-still-running, CopyDialog, natural race, restore or AT claim.\n", primaryOwner ? "primary" : "secondary");
        p.stage = -1; QCoreApplication::exit(0); return;
    }
    return;
}
