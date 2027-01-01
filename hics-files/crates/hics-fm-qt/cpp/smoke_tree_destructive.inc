// Actual Tree input and real confirmation. The driver owns the independent
// namespace/bytes/inode/journal oracle; no action is invoked directly here.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_DESTRUCTIVE") == 1) {
    static int stage = 0, barrierStage = -1;
    static bool dispatching = false, connected = false;
    static quint64 frame = 0, barrier = 0;
    static QElapsedTimer deadline;
    static QString captured, expectedSuccessor;
    if (!deadline.isValid()) deadline.start();
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(24, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "tree-destructive stage=%d: %s; error=%s\n", stage, why,
            qPrintable(model->property("trashError").toString()));
        stage = -1; finishSmoke(903);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 35000) { fail("own deadline"); return; }
    const bool move = qEnvironmentVariable("HICS_FM_TEST_TREE_DESTRUCTIVE_KIND") == "move";
    const bool mouseDelete = qEnvironmentVariableIntValue("HICS_FM_TEST_TREE_DELETE_MOUSE") == 1;
    const QString home = QDir::homePath();
    const auto uri = [&](const QString& path) { return QUrl::fromLocalFile(home + path).toString(QUrl::FullyEncoded); };
    const QString firstUri = uri("/one/a.txt"), secondUri = uri("/two/b.txt");
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* loader = view ? view->findChild<QObject*>("activeViewLoader") : nullptr;
    auto* projection = loader ? object(loader->property("item")) : nullptr;
    auto* tree = projection && projection->objectName() == "treeViewport" ? projection : nullptr;
    auto* menu = root->findChild<QObject*>("treeContextMenu");
    auto* dialog = root->findChild<QObject*>(move ? "moveDialog" : "permanentDeleteDialog");
    if (!view || (stage > 8 && stage != 71 && stage != 90 && !dialog)) { fail("missing real controls"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    auto readyFrame = [&] {
        if (barrierStage != stage) { barrierStage = stage; barrier = frame; window->update(); return false; }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    static ulong timestamp = 1800000;
    auto click = [&](QQuickItem* item, Qt::KeyboardModifiers modifiers = Qt::NoModifier,
                     Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        auto visible = item->mapRectToScene(item->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) visible = visible.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (visible.isEmpty()) return false;
        const auto point = visible.center();
        timestamp += 1000;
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
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../tree-destructive-fixture")) { fail("not owned fixture"); return; }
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
        auto* row = rowFor(uri(stage == 1 ? "/one" : "/two"));
        if (!row || metadata(row).value("loading").toBool()) return;
        if (metadata(row).value("expanded").toBool()) { ++stage; return; }
        auto* twisty = row->findChild<QQuickItem*>(qPrintable(QStringLiteral("treeTwisty-%1").arg(row->property("index").toInt())));
        ++stage;
        if (!click(twisty)) fail("physical tree twisty unavailable");
        return;
    }
    if (stage == 3) {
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
        // Freeze the actual next sibling before deletion. Collation can put
        // keep-link before keep.txt even though it was created last.
        if (!move) {
            QString rows;
            if (!QMetaObject::invokeMethod(model, "treeRowsJson", Q_RETURN_ARG(QString, rows))) {
                fail("cannot capture original order"); return;
            }
            const auto entries = QJsonDocument::fromJson(rows.toUtf8()).array();
            for (qsizetype i = 1; i < entries.size(); ++i) {
                if (entries.at(i - 1).toObject().value("uri").toString() == secondUri) {
                    expectedSuccessor = entries.at(i).toObject().value("uri").toString();
                    break;
                }
            }
            if (expectedSuccessor != uri("/two/keep.txt") && expectedSuccessor != uri("/two/keep-link")) {
                fail("fixture has no next surviving sibling"); return;
            }
        }
        captured = sources();
        const auto receipts = QJsonDocument::fromJson(captured.toUtf8()).array();
        QStringList observed;
        for (const auto receipt : receipts) {
            if (!receipt.toObject().value("identity").isObject()) { fail("missing frozen identity"); return; }
            observed.append(receipt.toObject().value("uri").toString());
        }
        if (observed.size() != 2 || !observed.contains(firstUri) || !observed.contains(secondUri)) { fail("snapshot differs from selected nested URIs"); return; }
        stage = move || mouseDelete ? 6 : 8;
        if (move || mouseDelete) { if (!click(b, Qt::NoModifier, Qt::RightButton)) fail("tree context not mouse reachable"); }
        else key(Qt::Key_Delete, Qt::ShiftModifier);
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
        auto* transfer = root->findChild<QQuickItem*>("treeContextTransferAction");
        if (!transfer || !click(transfer)) { fail("file actions not mouse reachable"); return; }
        stage = 71;
        return;
    }
    if (stage == 71) {
        auto* submenu = root->findChild<QObject*>("treeContextTransferMenu");
        if (!submenu || !submenu->property("opened").toBool() || !readyFrame()) return;
        auto* action = root->findChild<QQuickItem*>(move ? "treeMoveToAction" : "treeDeletePermanentlyAction");
        auto* list = qobject_cast<QQuickItem*>(object(submenu->property("contentItem")));
        if (!list || !action || !action->isEnabled()) { fail("missing menu action"); return; }
        if (list->property("moving").toBool()) return;
        const auto bounds = list->mapRectToScene(list->boundingRect());
        const auto row = action->mapRectToScene(action->boundingRect());
        if (!bounds.contains(row.center())) {
            static int attempts = 0;
            if (++attempts > 6) { fail("action unreachable after wheel scrolling"); return; }
            const auto point = bounds.center();
            const int angle = row.center().y() > bounds.bottom() ? -120 : 120;
            QMouseEvent motion(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            motion.setTimestamp(timestamp++);
            QCoreApplication::sendEvent(window, &motion);
            QWheelEvent wheel(point, window->mapToGlobal(point.toPoint()), QPoint(), QPoint(0, angle),
                              Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            wheel.setTimestamp(timestamp++);
            const auto prior = list->property("contentY").toDouble();
            QCoreApplication::sendEvent(window, &wheel);
            qInfo() << "tree menu wheel" << row << bounds << prior << list->property("contentY")
                    << list->property("contentHeight") << list->property("interactive");
            if (list->property("contentY").toDouble() == prior) { fail("context menu did not scroll"); return; }

            return;
        }
        stage = 8;
        if (!click(action)) fail("tree action not mouse reachable");
        return;
    }
    if (stage == 8) {
        if (!dialog || !dialog->property("opened").toBool() || menu->property("visible").toBool() || !readyFrame()) return;
        if (dialog->property("sourcesJson").toString() != captured) { fail("dialog did not freeze exact mixed receipts"); return; }
        if (!move) {
            auto* summary = dialog->findChild<QQuickItem*>("permanentDeleteSummary");
            if (!summary || !summary->isVisible() || dialog->property("count").toInt() != 2
                || !summary->property("text").toString().contains("2")
                || !summary->property("text").toString().contains("a.txt")
                || !summary->property("text").toString().contains("b.txt")) { fail("visible delete summary does not describe both targets"); return; }
        }
        capture(".confirmation.png", 81); return;
    }
    if (stage == 81) {
        if (!readyFrame()) return;
        stage = 9;
        if (move) {
            if (!click(dialog->findChild<QQuickItem*>("moveDestinationInput"))) { fail("destination input unavailable"); return; }
            key(Qt::Key_A, Qt::ControlModifier);
            for (const auto ch : home + "/destination") key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
            key(Qt::Key_Return);
        }
        return;
    }
    if (stage == 9) {
        if (move) {
            auto* picker = dialog->findChild<QObject*>("moveDestinationModel");
            if (!picker || picker->property("busy").toBool() || picker->property("location").toString() != home + "/destination") return;
        }
        if (!readyFrame()) return;
        if (dialog->property("sourcesJson").toString() != captured) { fail("confirmation receipts changed"); return; }
        stage = 10;
        if (!click(dialog->findChild<QQuickItem*>(move ? "moveConfirm" : "permanentDeleteConfirm"))) fail("real confirmation unavailable");
        return;
    }
    if (stage == 10) {
        if (dialog->property("visible").toBool() || model->property("trashing").toBool() || !readyFrame()) return;
        if (model->property("trashDone").toInt() != 2 || model->property("trashTotal").toInt() != 2
            || !model->property("trashError").toString().isEmpty()) { fail("mixed-parent operation incomplete"); return; }
        if (!move) { stage = 11; return; }
        stage = 13;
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
        auto* successor = rowFor(expectedSuccessor);
        if (!successor || !successor->property("selected").toBool()
            || view->property("selectionCount").toInt() != 1
            || view->property("retainedSelectionCount").toInt() != 1
            || !tree || tree->property("currentUri").toString() != expectedSuccessor) {
            std::fprintf(stderr, "tree successor selected=%d retained=%d cursor=%s\n", view->property("selectionCount").toInt(),
                view->property("retainedSelectionCount").toInt(), tree ? qPrintable(tree->property("currentUri").toString()) : "<none>");
            fail("delete did not select the next surviving identity"); return;
        }
        std::fprintf(stderr, "PASS: Tree deletion selects next surviving sibling after settled child listing\n");
        stage = 13;
    }
    if (stage == 13) {
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, move, mouseDelete] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(904); return; }
            std::fprintf(stderr, "PASS: tree mixed-parent %s via %s; physical twisties and Ctrl-selection; exact frozen receipts confirmed\n",
                move ? "move" : "delete", move || mouseDelete ? "context mouse" : "Shift+Delete");
            finishSmoke(0);
        });
        return;
    }
    return;
}
