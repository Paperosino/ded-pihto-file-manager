// Connected mixed-parent selection. The final model recreation is a controlled
// lifetime check, not a claim that Miller's LRU eviction was reached by a user.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_MIXED") == 1) {
    static int stage = 0, modeIndex = 0, barrierStage = -1, barrierMode = -1, recreations = 0;
    static bool dispatching = false, framesConnected = false;
    static QElapsedTimer deadline;
    static quint64 frame = 0, barrier = 0;
    static QString captured;
    static QPointer<QObject> peer;
    const QStringList modes{"list", "icons", "gallery", "columns", "tree"};
    if (!deadline.isValid()) deadline.start();
    if (!framesConnected) {
        framesConnected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "selection-mixed stage=%d mode=%d: %s\n", stage, modeIndex, why);
        stage = -1; QCoreApplication::exit(901);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 35000) { fail("deadline waiting for mixed-parent projection"); return; }
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* menu = root->findChild<QObject*>("viewMenu");
    if (!view || !menu) { fail("missing real view controls"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    auto readyFrame = [&] {
        if (barrierStage != stage || barrierMode != modeIndex) {
            barrierStage = stage; barrierMode = modeIndex; barrier = frame; window->update(); return false;
        }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    auto click = [&](QQuickItem* item, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        static ulong timestamp = 960000; timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, modifiers);
            event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers), release(QEvent::KeyRelease, code, modifiers);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto* loader = view->findChild<QObject*>("activeViewLoader");
    auto* projection = loader ? object(loader->property("item")) : nullptr;
    auto* tree = projection && projection->objectName() == "treeViewport" ? projection : nullptr;
    auto metadata = [](QQuickItem* row) {
        const auto value = row ? row->property("modelData") : QVariant();
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toVariant().toMap() : value.toMap();
    };
    auto rowFor = [&](const QString& suffix) -> QQuickItem* {
        if (!tree) return nullptr;
        for (int index = 0; index < tree->property("count").toInt(); ++index) {
            QQuickItem* row = nullptr;
            QMetaObject::invokeMethod(tree, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index));
            if (row && row->property("index").toInt() == index
                && metadata(row).value("uri").toString().endsWith(suffix)) return row;
        }
        return nullptr;
    };
    auto toggle = [&](QQuickItem* row) {
        if (!row || !metadata(row).value("directory").toBool()) return false;
        auto* twisty = row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt())));
        return click(twisty);
    };
    auto sources = [&] {
        QVariant value;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value));
        return value.toString();
    };
    auto exactSources = [&](const QString& text) {
        const auto expected = QJsonDocument::fromJson(captured.toUtf8()).array();
        const auto actual = QJsonDocument::fromJson(text.toUtf8()).array();
        return expected.size() == 2 && actual.size() == 2 && actual.contains(expected[0]) && actual.contains(expected[1]);
    };
    auto counts = [&](int visible, int retained) {
        return view->property("selectionCount").toInt() == visible
            && view->property("retainedSelectionCount").isValid()
            && view->property("retainedSelectionCount").toInt() == retained;
    };
    if (stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../selection-context-fixture")) { fail("not owned fixture"); return; }
        if (!QFile::exists(QDir::homePath() + "/folder/one/target.txt")
            || !QFile::exists(QDir::homePath() + "/folder/two/target.txt")) { fail("mixed-parent fixture missing"); return; }
        auto* viewport = projection ? object(projection->property("viewport")) : nullptr;
        QQuickItem* first = nullptr;
        if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, first), Q_ARG(int, 0));
        if (!first || !readyFrame()) return;
        if (first->property("index").toInt() != 0 || first->property("entryUri").toString().isEmpty()) { fail("initial current delegate unavailable"); return; }
        stage = 1;
        if (!click(first)) { fail("cannot focus real initial delegate"); return; }
        key(Qt::Key_4, Qt::ControlModifier); return;
    }
    if (stage == 1 || stage == 2 || stage == 3) {
        if (!tree || !readyFrame()) return;
        const QString suffix = stage == 1 ? "/folder" : stage == 2 ? "/folder/one" : "/folder/two";
        auto* row = rowFor(suffix); if (!row) return;
        const auto data = metadata(row);
        if (data.value("loading").toBool()) return;
        if (data.value("expanded").toBool()) { ++stage; return; }
        ++stage; if (!toggle(row)) fail("cannot physically expand current tree row"); return;
    }
    if (stage == 4) {
        auto* a = rowFor("/folder/one/target.txt");
        auto* b = rowFor("/folder/two/target.txt");
        if (!a || !b || !readyFrame()) return;
        stage = 5; if (!click(a)) fail("cannot select first nested target"); return;
    }
    if (stage == 5) {
        auto* a = rowFor("/folder/one/target.txt"); auto* b = rowFor("/folder/two/target.txt");
        if (!a || !b || !readyFrame()) return;
        if (!counts(1, 1) || !a->property("selected").toBool()) { fail("first target selection failed"); return; }
        stage = 6; if (!click(b, Qt::ControlModifier)) fail("cannot Ctrl-add second parent target"); return;
    }
    if (stage == 6) {
        if (!readyFrame()) return;
        auto* a = rowFor("/folder/one/target.txt"); auto* b = rowFor("/folder/two/target.txt");
        if (!a || !b || !counts(2, 2) || !a->property("selected").toBool() || !b->property("selected").toBool()) { fail("mixed parents collided or lost selected delegates"); return; }
        captured = sources();
        const auto receipt = QJsonDocument::fromJson(captured.toUtf8()).array();
        QStringList uris;
        for (const auto value : receipt) {
            if (!value.toObject().value("identity").isObject()) { fail("missing frozen physical identity"); return; }
            uris.append(value.toObject().value("uri").toString());
        }
        if (uris.size() != 2 || !uris.contains(metadata(a).value("uri").toString()) || !uris.contains(metadata(b).value("uri").toString())) { fail("mixed receipt targets differ"); return; }
        stage = 7; if (!toggle(rowFor("/folder/one"))) fail("cannot collapse one parent"); return;
    }
    if (stage == 7) {
        if (!readyFrame()) return;
        auto* one = rowFor("/folder/one"); auto* b = rowFor("/folder/two/target.txt");
        const auto visible = QJsonDocument::fromJson(sources().toUtf8()).array();
        const auto original = QJsonDocument::fromJson(captured.toUtf8()).array();
        if (!one || !b || !counts(1, 2) || one->property("selected").toBool() || !b->property("selected").toBool()
            || visible.size() != 1 || !original.contains(visible[0])
            || !visible[0].toObject().value("uri").toString().endsWith("/folder/two/target.txt")) { fail("collapse retargeted selection to parent or lost hidden child"); return; }
        stage = 8; if (!click(root->findChild<QQuickItem*>("viewButton"))) fail("view menu unavailable"); return;
    }
    if (stage == 8) {
        if (!menu->property("opened").toBool()) return;
        stage = 9; if (!click(root->findChild<QQuickItem*>(qPrintable("viewMode-" + modes[modeIndex])))) fail("mode choice unavailable"); return;
    }
    if (stage == 9) {
        if (menu->property("visible").toBool() || view->property("mode").toString() != modes[modeIndex] || !readyFrame()) return;
        if (modes[modeIndex] != "tree") {
            if (!counts(0, 2) || sources() != "[]") { fail("flat projection selected unrelated root EntryId"); return; }
            ++modeIndex; stage = 8;
            if (!click(root->findChild<QQuickItem*>("viewButton"))) fail("view menu unavailable");
            return;
        }
        if (!tree) return;
        stage = 10; return;
    }
    if (stage == 10 || stage == 11 || stage == 12) {
        if (!tree || !readyFrame()) return;
        const QString suffix = stage == 10 ? "/folder" : stage == 11 ? "/folder/one" : "/folder/two";
        auto* row = rowFor(suffix); if (!row) return;
        const auto data = metadata(row);
        if (data.value("loading").toBool()) return;
        if (data.value("expanded").toBool()) { ++stage; return; }
        ++stage; if (!toggle(row)) fail("cannot reexpand current parent"); return;
    }
    if (stage == 13) {
        auto* a = rowFor("/folder/one/target.txt"); auto* b = rowFor("/folder/two/target.txt");
        if (!a || !b || !readyFrame()) return;
        if (!counts(2, 2) || !exactSources(sources()) || !a->property("selected").toBool() || !b->property("selected").toBool()) { fail("recreated Tree failed original mixed receipts"); return; }
        if (tree->property("currentUri").toString() != metadata(b).value("uri").toString()) { fail("async Tree did not restore/reveal selection lead B"); return; }
        stage = 20; return;
    }
    if (stage == 20) {
        // Controlled real model lifetime: shares the root Arc, loads only parent
        // one, is destroyed, then recreated. This does not exercise Miller LRU.
        QQmlExpression create(m_engine.rootContext(), root,
            QStringLiteral("Qt.createQmlObject('import Hics.Files 1.0; FolderModel {}', this)"));
        const QVariant created = create.evaluate(); peer = object(created);
        if (create.hasError() || !peer) { qWarning() << create.error(); fail("controlled FolderModel creation failed"); return; }
        bool attached = false, loaded = false;
        auto* owner = qobject_cast<FolderModelShim*>(model);
        const QString location = QUrl::fromLocalFile(QDir::homePath() + "/folder/one").toString();
        if (!owner || !QMetaObject::invokeMethod(peer, "attachSelectionContext", Q_RETURN_ARG(bool, attached), Q_ARG(FolderModelShim*, owner)) || !attached
            || !QMetaObject::invokeMethod(peer, "loadProjection", Q_RETURN_ARG(bool, loaded), Q_ARG(QString, location)) || !loaded) { fail("controlled model attach/load failed"); return; }
        stage = 21; return;
    }
    if (stage == 21) {
        if (!peer || peer->property("busy").toBool() || peer->property("refreshing").toBool() || peer->property("sorting").toBool()) return;
        QString visible;
        QMetaObject::invokeMethod(peer, "selectedSourcesJson", Q_RETURN_ARG(QString, visible));
        const auto receipt = QJsonDocument::fromJson(visible.toUtf8()).array();
        const auto original = QJsonDocument::fromJson(captured.toUtf8()).array();
        if (peer->property("selectedCount").toInt() != 1 || peer->property("retainedSelectionCount").toInt() != 2
            || receipt.size() != 1 || !original.contains(receipt[0])
            || !receipt[0].toObject().value("uri").toString().endsWith("/folder/one/target.txt")
            || !counts(2, 2) || !exactSources(sources())) { fail("controlled projection recreation lost mixed context"); return; }
        delete peer.data(); peer.clear();
        if (++recreations < 2) { stage = 20; return; }
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(902); return; }
            std::fprintf(stderr, "PASS: mixed-parent Tree receipts survive collapse and List Icons Gallery Columns; actual Tree delegates and lead restored; controlled FolderModel destruction/recreation retains shared owner\n");
            QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
