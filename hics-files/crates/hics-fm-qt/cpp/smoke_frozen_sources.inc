// Controlled mutation while a real confirmation is open, not natural user input
// through a modal surface. The Python driver independently checks the whole fixture.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FROZEN_SOURCES") == 1) {
    static int stage = 0, barrierStage = -1;
    static bool dispatching = false, connected = false;
    static quint64 frames = 0, barrier = 0;
    static QElapsedTimer elapsed;
    static ulong timestamp = 1500000;
    if (!elapsed.isValid()) elapsed.start();
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "frozen-sources stage=%d: %s; error=%s\n", stage, why,
            qPrintable(model->property("trashError").toString()));
        QCoreApplication::exit(896);
    };
    if (elapsed.elapsed() > 25000) { fail("own deadline"); return; }
    if (stage == -1) return;
    const bool move = qEnvironmentVariable("HICS_FM_TEST_FROZEN_KIND") == "move";
    const bool swap = qEnvironmentVariableIntValue("HICS_FM_TEST_FROZEN_SWAP") == 1;
    const auto source = qEnvironmentVariable("HICS_FM_TEST_FROZEN_SOURCE_URI");
    const auto destination = QDir::homePath() + "/destination";
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* dialog = root->findChild<QObject*>(move ? "moveDialog" : "permanentDeleteDialog");
    auto frameReady = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frames; window->update(); return false; }
        if (frames <= barrier) { window->update(); return false; }
        return true;
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        QRectF visible = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center(); timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent down(QEvent::KeyPress, code, modifiers, text), up(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
    };
    auto rowFor = [&](const QString& uri) {
        for (int index = 0; index < model->property("count").toInt(); ++index) {
            QString observed;
            if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, observed), Q_ARG(int, index))) return -1;
            if (observed == uri) return index;
        }
        return -1;
    };
    if (!view || !dialog) { fail("missing real view/dialog"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("sorting").toBool() || !frameReady()) return;
    if (stage == 0) {
        if (!QFile::exists(QDir::homePath() + "/../frozen-source-fixture")) { fail("private fixture marker missing"); return; }
        const int index = rowFor(source);
        auto* viewport = view->findChild<QObject*>("listViewport");
        QQuickItem* row = nullptr;
        if (index < 0 || !viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index))
            || !row || row->property("entryUri").toString() != source || !click(row)) { fail("cannot select actual source row"); return; }
        stage = 1; return;
    }
    if (stage == 1) {
        if (model->property("selectedCount").toInt() != 1) { fail("source selection missing"); return; }
        stage = 2;
        if (move) { if (!click(root->findChild<QQuickItem*>("moveToButton"))) fail("move action unavailable"); }
        else key(Qt::Key_Delete, Qt::ShiftModifier);
        return;
    }
    if (stage == 2) {
        if (!dialog->property("opened").toBool()) return;
        const auto captured = dialog->property("sourcesJson").toString();
        if (captured.isEmpty() || !captured.contains(source)) { fail("dialog has no frozen source payload"); return; }
        const int keep = rowFor(QUrl::fromLocalFile(QDir::homePath() + "/keep.txt").toString(QUrl::FullyEncoded));
        if (keep < 0 || !QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, keep), Q_ARG(int, 0))) { fail("controlled selection mutation failed"); return; }
        if (swap) {
            const auto path = QByteArray::fromHex(qgetenv("HICS_FM_TEST_FROZEN_SOURCE_HEX"));
            if (path.isEmpty() || std::rename(path.constData(), (path + ".saved").constData()) != 0) { fail("fixture swap rename failed"); return; }
            auto* file = std::fopen(path.constData(), "wb");
            if (!file) { fail("fixture replacement create failed"); return; }
            const bool written = std::fwrite("replacement", 1, 11, file) == 11;
            const bool closed = std::fclose(file) == 0;
            if (!written || !closed) { fail("fixture replacement write failed"); return; }
        }
        // Deliberate model navigation while modal: a controlled integration seam,
        // proving confirmation does not read the new location/selection.
        bool opened = false;
        if (!QMetaObject::invokeMethod(model, "openDirectory", Q_RETURN_ARG(bool, opened), Q_ARG(QString, destination)) || !opened) { fail("controlled source navigation failed"); return; }
        if (move) {
            auto* input = dialog->findChild<QQuickItem*>("moveDestinationInput");
            if (!click(input)) { fail("destination field unavailable"); return; }
            key(Qt::Key_A, Qt::ControlModifier);
            for (const auto ch : destination) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
            key(Qt::Key_Return);
        }
        stage = 3; return;
    }
    if (stage == 3) {
        if (move) {
            auto* picker = dialog->findChild<QObject*>("moveDestinationModel");
            if (!picker || picker->property("busy").toBool() || picker->property("location").toString() != destination) return;
        }
        stage = 4;
        if (!click(dialog->findChild<QQuickItem*>(move ? "moveConfirm" : "permanentDeleteConfirm"))) { fail("confirmation not mouse reachable"); return; }
        return;
    }
    if (stage == 4) {
        if (dialog->property("visible").toBool() || model->property("trashing").toBool()) return;
        if (swap) {
            if (model->property("trashDone").toInt() != 0
                || !model->property("trashError").toString().contains("The source has changed.")) { fail("replacement was not explicitly refused with the correct reason"); return; }
        } else if (model->property("trashDone").toInt() != 1 || !model->property("trashError").toString().isEmpty()) { fail("captured operation did not complete"); return; }
        std::fprintf(stderr, "PASS: frozen %s source survives controlled selection and location mutation; replacement=%d\n", move ? "move" : "delete", swap);
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear(); QCoreApplication::exit(saved ? 0 : 897);
        });
        return;
    }
    return;
}
