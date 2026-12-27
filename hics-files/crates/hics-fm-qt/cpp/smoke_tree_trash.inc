// Actual Tree input: plain Delete or a physical context-menu click. The driver owns the independent
// namespace/bytes/inode/journal oracle; no action is invoked directly here.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_TRASH") == 1) {
    static int stage = 0, barrierStage = -1;
    static bool dispatching = false, connected = false;
    static quint64 frame = 0, barrier = 0;
    static QElapsedTimer deadline;
    static QString captured;
    if (!deadline.isValid()) deadline.start();
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "tree-trash stage=%d: %s; error=%s\n", stage, why,
            qPrintable(model->property("trashError").toString()));
        stage = -1; finishSmoke(903);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 35000) { fail("own deadline"); return; }
    const bool mouseDelete = qEnvironmentVariableIntValue("HICS_FM_TEST_TREE_TRASH_MOUSE") == 1;
    const QString home = QDir::homePath();
    const auto uri = [&](const QString& path) { return QUrl::fromLocalFile(home + path).toString(QUrl::FullyEncoded); };
    const bool coveredChild = qEnvironmentVariableIntValue("HICS_FM_TEST_TREE_TRASH_COVERED_CHILD") == 1;
    const QString firstUri = uri("/one/a.txt");
    const QString secondUri = uri(coveredChild ? "/one/a.txt/child.txt" : "/two/a.txt");
    static QString successorUri;
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* loader = view ? view->findChild<QObject*>("activeViewLoader") : nullptr;
    auto* projection = loader ? object(loader->property("item")) : nullptr;
    auto* tree = projection && projection->objectName() == "treeViewport" ? projection : nullptr;
    auto* menu = root->findChild<QObject*>("treeContextMenu");
    if (!view) { fail("missing real controls"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    auto readyFrame = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frame; window->update(); return false; }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    auto click = [&](QQuickItem* item, Qt::KeyboardModifiers modifiers = Qt::NoModifier,
                     Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto visible = item->mapRectToScene(item->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center();
        static ulong timestamp = 1800000; timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : button,
                type == QEvent::MouseButtonPress ? button : Qt::NoButton, modifiers);
            event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto metadata = [](QQuickItem* row) {
        const auto value = row ? row->property("modelData") : QVariant();
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toVariant().toMap() : value.toMap();
    };
    auto rowFor = [&](const QString& wanted) -> QQuickItem* {
        if (!tree) return nullptr;
        for (int index = 0; index < tree->property("count").toInt(); ++index) {
            QQuickItem* row = nullptr;
            if (!QMetaObject::invokeMethod(tree, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index))) return nullptr;
            if (row && row->property("index").toInt() == index && metadata(row).value("uri").toString() == wanted) return row;
        }
        return nullptr;
    };
    auto sources = [&] {
        QVariant value;
        if (!QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, value))) return QString();
        return value.toString();
    };
    auto capture = [&](const QString& suffix, int nextStage) {
        stage = 90; // No further input until this actual frame has been saved.
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("intermediate capture unavailable"); return; }
        const auto path = qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + suffix;
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, path, nextStage] {
            const bool saved = m_copyJobGrab->saveToFile(path);
            m_copyJobGrab.clear();
            if (!saved) { stage = -1; finishSmoke(904); return; }
            stage = nextStage;
        });
    };
    if (stage == 0) {
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../tree-trash-fixture")) { fail("not owned fixture"); return; }
        auto* viewport = view->findChild<QObject*>("listViewport");
        QQuickItem* row = nullptr;
        if (!viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0))
            || !row || !readyFrame()) return;
        if (menu) { fail("tree menu allocated before entering tree mode"); return; }
        stage = 1;
        if (!click(row)) { fail("initial delegate not reachable"); return; }
        key(Qt::Key_4, Qt::ControlModifier); return;
    }
    if (stage == 1 && !tree) return;
    if (!menu) { fail("missing menu after switching to tree"); return; }
    if (stage == 1 || stage == 2) {
        if (!tree || !readyFrame()) return;
        auto* row = rowFor((stage == 1 ? uri("/one") : coveredChild ? firstUri : uri("/two")));
        if (!row || metadata(row).value("loading").toBool()) return;
        if (metadata(row).value("expanded").toBool()) { ++stage; return; }
        auto* twisty = row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt())));
        ++stage;
        if (!click(twisty)) fail("physical tree twisty unavailable");
        return;
    }
    if (stage == 3) {
        QString rows;
        if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, rows))) { fail("cannot inspect Tree projection"); return; }
        for (const auto entry : QJsonDocument::fromJson(rows.toUtf8()).array())
            if (entry.toObject().value("loading").toBool()) return;
        auto* a = rowFor(firstUri); auto* b = rowFor(secondUri);
        if (!a || !b || !readyFrame()) return;
        stage = 4; if (!click(a)) fail("first nested delegate unavailable"); return;
    }
    if (stage == 4) {
        auto* a = rowFor(firstUri); auto* b = rowFor(secondUri);
        if (!a || !b || !readyFrame()) return;
        if (view->property("selectionCount").toInt() != 1 || !a->property("selected").toBool()) { fail("first nested selection missing"); return; }
        if (!revealTreeTarget(qobject_cast<QQuickItem*>(tree), b)) return;
        stage = 5; if (!click(b, Qt::ControlModifier)) fail("Ctrl-click second nested delegate unavailable"); return;
    }
    if (stage == 5) {
        auto* a = rowFor(firstUri); auto* b = rowFor(secondUri);
        if (!a || !b || !readyFrame()) return;
        if (view->property("selectionCount").toInt() != 2 || view->property("retainedSelectionCount").toInt() != 2
            || !a->property("selected").toBool() || !b->property("selected").toBool()) { fail("actual mixed-parent selection missing"); return; }
        // Freeze the displayed order before dispatch. A removed parent's
        // descendants also disappear, even if they were not selected.
        QString before;
        if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, before))) {
            fail("cannot capture original Tree order"); return;
        }
        bool pastCursor = false;
        for (const auto entry : QJsonDocument::fromJson(before.toUtf8()).array()) {
            const auto path = entry.toObject().value("uri").toString();
            if (path == secondUri) { pastCursor = true; continue; }
            if (!pastCursor || path.startsWith(firstUri + '/') || path.startsWith(secondUri + '/')) continue;
            successorUri = path;
            break;
        }
        if (coveredChild ? (successorUri != uri("/one/keep.txt") && successorUri != uri("/one/dangling"))
                         : (successorUri != uri("/two/keep.txt") && successorUri != uri("/two/keep-link"))) {
            fail("fixture has no next surviving sibling"); return;
        }
        captured = sources();
        const auto receipts = QJsonDocument::fromJson(captured.toUtf8()).array();
        QStringList observed;
        for (const auto receipt : receipts) {
            if (!receipt.toObject().value("identity").isObject()) { fail("missing frozen identity"); return; }
            observed.append(receipt.toObject().value("uri").toString());
        }
        if (observed.size() != 2 || !observed.contains(firstUri) || !observed.contains(secondUri)) { fail("snapshot differs from selected nested URIs"); return; }
        stage = mouseDelete ? 6 : 10;
        if (mouseDelete) { if (!click(b, Qt::NoModifier, Qt::RightButton)) fail("tree context not mouse reachable"); }
        else key(Qt::Key_Delete);
        return;
    }
    if (stage == 6) {
        if (!menu->property("opened").toBool() || !readyFrame()) return;
        if (sources() != captured) { fail("context click changed mixed selection"); return; }
        auto* plate = qobject_cast<QQuickItem*>(object(menu->property("background")));
        if (!plate) { fail("context plate unavailable"); return; }
        const auto bounds = plate->mapRectToScene(plate->boundingRect());
        if (!QRectF(0, 0, window->width(), window->height()).adjusted(-1, -1, 1, 1).contains(bounds)) {
            std::fprintf(stderr, "tree context scene=(%.1f,%.1f %.1fx%.1f) popup=(%.1f,%.1f %.1fx%.1f)\n",
                bounds.x(), bounds.y(), bounds.width(), bounds.height(), menu->property("x").toDouble(),
                menu->property("y").toDouble(), menu->property("width").toDouble(), menu->property("height").toDouble());
            fail("context surface escapes the window"); return;
        }
        capture(".context.png", 7); return;
    }
    if (stage == 7) {
        if (!menu->property("opened").toBool() || !readyFrame()) return;
        auto* action = root->findChild<QQuickItem*>("treeTrashAction");
        auto* list = qobject_cast<QQuickItem*>(object(menu->property("contentItem")));
        if (!revealTreeTarget(list, action)) return;
        stage = 10;
        if (!click(action)) fail("tree Trash action not mouse reachable");
        return;
    }
    if (stage == 10) {
        if (menu->property("visible").toBool() || model->property("trashing").toBool() || !readyFrame()) return;
        if (model->property("trashDone").toInt() != 2 || model->property("trashTotal").toInt() != 2
            || !model->property("trashError").toString().isEmpty()) { fail("mixed-parent Trash incomplete"); return; }
        stage = 11; return;
    }
    if (stage == 11) {
        QString rows;
        if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, rows))) { fail("cannot inspect settled Tree projection"); return; }
        const auto entries = QJsonDocument::fromJson(rows.toUtf8()).array();
        for (const auto entry : entries)
            if (entry.toObject().value("loading").toBool()) return;
        stage = 12; return;
    }
    if (stage == 12) {
        if (!readyFrame()) return;
        auto* successor = rowFor(successorUri);
        if (!successor || !successor->property("selected").toBool()
            || view->property("selectionCount").toInt() != 1
            || view->property("retainedSelectionCount").toInt() != 1
            || !tree || !tree->property("activeFocus").toBool() || tree->property("currentUri").toString() != successorUri) {
            std::fprintf(stderr, "tree successor selected=%d retained=%d expected=%s focus=%d cursor=%s\n", view->property("selectionCount").toInt(),
                view->property("retainedSelectionCount").toInt(), qPrintable(successorUri), tree && tree->property("activeFocus").toBool(), tree ? qPrintable(tree->property("currentUri").toString()) : "<none>");
            fail("delete did not select the next surviving identity"); return;
        }
        std::fprintf(stderr, "PASS: Tree deletion focuses the next surviving row from the original projection\n");
        stage = 13;
    }
    if (stage == 13) {
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, mouseDelete] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(904); return; }
            std::fprintf(stderr, "PASS: tree mixed-parent %s via %s; physical twisties and Ctrl-selection; exact frozen receipts confirmed\n",
                "trash", mouseDelete ? "context mouse" : "Delete");
            finishSmoke(0);
        });
        return;
    }
    return;
}
