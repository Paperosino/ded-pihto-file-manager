// Controlled input into the actual application root; disk oracle belongs to Python.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_PLACES")) {
    struct PlacesProbe {
        int stage = 0, barrierStage = -1;
        quint64 frames = 0, barrier = 0;
        bool connected = false, dispatching = false;
        ulong timestamp = 2900000;
        QElapsedTimer deadline;
    };
    static PlacesProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frames; }, Qt::QueuedConnection);
    }
    if (p.stage < 0) return;
    QTimer::singleShot(25, this, &SmokeProbe::check);
    if (p.dispatching) return;
    QScopedValueRollback<bool> guard(p.dispatching, true);
    auto fail = [&](const char* text) {
        std::fprintf(stderr, "places stage=%d: %s\n", p.stage, text);
        p.stage = -1; QCoreApplication::exit(892);
    };
    if (p.deadline.elapsed() > 14000) { fail("deadline"); return; }
    const QString phase = qEnvironmentVariable("HICS_FM_SMOKE_PLACES");
    auto* places = root->findChild<QObject*>("placesModel");
    const bool narrow = root->property("narrowPlaces").toBool();
    auto* sidebar = root->findChild<QQuickItem*>(narrow ? "narrowPlacesSidebar" : "widePlacesSidebar");
    auto* drawer = root->findChild<QObject*>("placesDrawer");
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* list = sidebar ? sidebar->findChild<QQuickItem*>("placesList") : nullptr;
    auto* editor = sidebar ? sidebar->findChild<QObject*>("bookmarkEditor") : nullptr;
    auto* name = editor ? editor->findChild<QQuickItem*>("bookmarkName") : nullptr;
    auto* save = editor ? editor->findChild<QQuickItem*>("bookmarkSave") : nullptr;
    if (!places || !sidebar || !drawer || !view || !list || !editor || !name || !save) { fail("missing product object"); return; }
    auto ready = [&] { return places->property("ready").toBool() && !places->property("busy").toBool() && !model->property("busy").toBool() && root->property("fontsReady").toBool(); };
    auto entries = [&] { return QJsonDocument::fromJson(places->property("entries").toString().toUtf8()).array(); };
    auto entry = [&](const QString& id) {
        for (const auto& value : entries()) if (value.toObject().value("id").toString() == id) return value.toObject();
        return QJsonObject();
    };
    auto focusEntry = [&](const QString& id) {
        const auto rows = entries();
        for (int i = 0; i < rows.size(); ++i) if (rows.at(i).toObject().value("id").toString() == id) {
            list->setProperty("currentIndex", i); list->forceActiveFocus(); return true;
        }
        return false;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto pointer = [&](QQuickItem* target) {
        if (!target || !target->isVisible() || !target->isEnabled() || !target->window()) return false;
        const auto point = target->mapToScene(QPointF(target->width()/2, target->height()/2));
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(++p.timestamp); press.setTimestamp(++p.timestamp); release.setTimestamp(++p.timestamp);
        QCoreApplication::sendEvent(target->window(), &move); QCoreApplication::sendEvent(target->window(), &press);
        const bool delivered = target->property("down").toBool();
        QCoreApplication::sendEvent(target->window(), &release); return delivered;
    };
    auto frameReady = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frames; window->update(); return false; }
        if (p.frames <= p.barrier) { window->update(); return false; }
        return true;
    };
    if (p.stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../places-fixture")) { fail("not a private fixture"); return; }
        if (!ready()) return;
        if (!places->property("error").toString().isEmpty()) { fail("initial places error"); return; }
        if (entry("fixture-missing").isEmpty() || entry("fixture-missing").value("available").toBool()) { fail("missing bookmark was removed or marked available"); return; }
        if (phase == "read") {
            if (entry("home").value("label").toString() != "Renamed home" || entry("home").value("bookmarkId").toString().isEmpty()) { fail("restart lost label/id"); return; }
            // Atomic outside replacement must be observed without refresh or page recreation.
            const QString path = qEnvironmentVariable("XDG_CONFIG_HOME") + "/hics-fm/bookmarks.toml";
            QFile input(path); if (!input.open(QIODevice::ReadOnly)) { fail("cannot read private bookmarks"); return; }
            QByteArray bytes = input.readAll(); input.close();
            if (!bytes.contains("Missing fixture")) { fail("missing outside-change target"); return; }
            bytes.replace("Missing fixture", "Externally changed");
            QSaveFile output(path); if (!output.open(QIODevice::WriteOnly) || output.write(bytes) != bytes.size() || !output.commit()) { fail("outside atomic write failed"); return; }
            p.stage = 20; return;
        }
        if (phase != "write") { fail("unknown phase"); return; }
        if (narrow) { key(Qt::Key_F9); p.stage = 10; return; }
        p.stage = 1; return;
    }
    if (p.stage == 10) { if (!drawer->property("opened").toBool() || !frameReady()) return; p.stage = 1; }
    if (p.stage == 1) {
        if (!frameReady()) return;
        if (!pointer(sidebar->findChild<QQuickItem*>("place-root"))) { fail("cannot click root destination"); return; }
        p.stage = 2; return;
    }
    if (p.stage == 2) {
        if (!ready()) return;
        if (model->property("location").toString() != "/") { fail("root destination did not navigate"); return; }
        if (!pointer(root->findChild<QQuickItem*>("homeButton"))) { fail("cannot return Home"); return; }
        p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!ready() || model->property("location").toString() != QDir::homePath()) return;
        key(Qt::Key_D, Qt::ControlModifier); p.stage = 4; return;
    }
    if (p.stage == 4 || p.stage == 6) {
        if (!editor->property("opened").toBool() || !frameReady()) return;
        name->forceActiveFocus(); key(Qt::Key_A, Qt::ControlModifier);
        key(Qt::Key_unknown, Qt::NoModifier, p.stage == 4 ? "Saved home" : "Renamed home");
        if (!pointer(save)) { fail("cannot click bookmark Save"); return; }
        p.stage = p.stage == 4 ? 5 : 7; return;
    }
    if (p.stage == 5) {
        if (!ready() || editor->property("visible").toBool()) return;
        if (entry("home").value("label").toString() != "Saved home") { fail("add did not publish committed label"); return; }
        if (!focusEntry("home")) { fail("cannot focus saved Home bookmark"); return; }
        key(Qt::Key_F2); p.stage = 6; return;
    }
    if (p.stage == 7) {
        if (!ready() || editor->property("visible").toBool()) return;
        if (entry("home").value("label").toString() != "Renamed home") { fail("rename not committed"); return; }
        if (!focusEntry("home")) { fail("cannot focus Home for reorder"); return; }
        key(Qt::Key_Up, Qt::AltModifier); p.stage = 8; return;
    }
    if (p.stage == 8) {
        if (!ready()) return;
        if (entry("home").value("bookmarkIndex").toInt() != 1) { fail("Alt Up did not persist order"); return; }
        if (!focusEntry("XDG_DOCUMENTS_DIR")) { fail("cannot focus Documents bookmark"); return; }
        key(Qt::Key_Delete); p.stage = 9; return;
    }
    if (p.stage == 9) {
        if (!ready()) return;
        if (!entry("XDG_DOCUMENTS_DIR").value("bookmarkId").toString().isEmpty()) { fail("Delete did not remove only bookmark"); return; }
        if (!QFileInfo(QDir::homePath() + "/Documents").isDir()) { fail("bookmark Delete removed folder"); return; }
        key(Qt::Key_F9); p.stage = 11; return;
    }
    if (p.stage == 11) {
        if ((narrow && drawer->property("visible").toBool()) || (!narrow && root->property("placesVisible").toBool())) return;
        key(Qt::Key_F9); p.stage = 12; return;
    }
    if (p.stage == 12) {
        if ((narrow && !drawer->property("opened").toBool()) || (!narrow && !root->property("placesVisible").toBool()) || !frameReady()) return;
        p.stage = 30; return;
    }
    if (p.stage == 20) {
        if (!ready() || entry("fixture-missing").value("label").toString() != "Externally changed") return;
        if (entry("fixture-missing").value("available").toBool()) { fail("outside update lost unavailable state"); return; }
        if (narrow) key(Qt::Key_F9);
        p.stage = 30; return;
    }
    if (p.stage == 30) {
        if ((narrow && !drawer->property("opened").toBool()) || !frameReady()) return;
        if (!places->property("error").toString().isEmpty()) { fail("unexpected final places error"); return; }
        const auto rows = entries();
        QFile report(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".json");
        if (!report.open(QIODevice::WriteOnly) || report.write(QJsonDocument(rows).toJson()) < 0) { fail("cannot write oracle snapshot"); return; }
        report.close();
        p.stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("cannot grab real root"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, phase] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".png");
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(893); return; }
            std::fprintf(stderr, "PASS: places %s real-root input and committed state\n", qPrintable(phase));
            QCoreApplication::exit(0);
        });
    }
    return;
}
