// Actual projection selection, not just the backing FolderModel count (SEL-028/031).
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_HANDOFF") == 1) {
    static int stage = 0, projection = 0, arrows = 0;
    static bool dispatching = false;
    static QString expectedSources, expectedUri, expectedLocation;
    static QElapsedTimer lifetime;
    static quint64 frameSerial = 0, barrierSerial = 0;
    static int barrierProjection = -1;
    static bool observingFrames = false;
    if (!observingFrames) {
        observingFrames = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frameSerial; }, Qt::QueuedConnection);
    }
    if (!lifetime.isValid()) lifetime.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "selection-handoff stage=%d projection=%d: %s\n", stage, projection, why);
        QCoreApplication::exit(890);
    };
    if (lifetime.elapsed() > 20000) { fail("timeout waiting for actual projection"); return; }
    if (stage == -1) return;
    if (stage == 10) { QCoreApplication::exit(0); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    const bool far = qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_FAR") == 1;
    const int childCount = far ? 102 : 2;
    auto* menu = root->findChild<QObject*>("viewMenu");
    if (!view || !menu) { fail("missing view/menu"); return; }
    if (!root->property("fontsReady").toBool()) return;
    std::function<QQuickItem*(QQuickItem*, const QString&)> findVisual =
        [&](QQuickItem* item, const QString& name) -> QQuickItem* {
            if (!item || !item->isVisible()) return nullptr;
            if (item->objectName() == name) return item;
            for (auto* child : item->childItems()) if (auto* found = findVisual(child, name)) return found;
            return nullptr;
        };
    auto visual = [&](const QString& name) { return findVisual(view, name); };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        static ulong timestamp = 600000;
        timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(timestamp++);
            QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code) {
        QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier), release(QEvent::KeyRelease, code, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto openMenu = [&](int next) {
        arrows = 0;
        stage = next;
        if (!click(root->findChild<QQuickItem*>("viewButton"))) fail("View button unavailable");
    };
    auto chooseMode = [&](const QString& mode, int next) {
        if (!menu->property("opened").toBool()) return;
        stage = next;
        if (!click(root->findChild<QQuickItem*>(("viewMode-" + mode).toUtf8().constData()))) fail("mode choice unavailable");
    };
    auto* columns = visual("columnsView");
    const auto activeValue = columns ? columns->property("activeDirectoryModel") : QVariant();
    QObject* active = activeValue.value<QObject*>();
    if (!active && activeValue.canConvert<QJSValue>()) active = activeValue.value<QJSValue>().toQObject();
    if (stage == 0) { if (!model->property("busy").toBool()) openMenu(1); return; }
    if (stage == 1) { chooseMode("columns", 2); return; }
    if (stage == 2) {
        if (menu->property("visible").toBool() || !columns || !active || active->property("busy").toBool()) return;
        for (int i = 0; i < active->property("count").toInt(); ++i) {
            auto* row = visual(QStringLiteral("columnsRow-0-%1").arg(i));
            if (row && row->property("isDirectory").toBool()) {
                stage = 3;
                if (!click(row)) fail("directory row unavailable");
                return;
            }
        }
        return;
    }
    if (stage == 3) {
        if (!columns || columns->property("columnCount").toInt() != 2) return;
        if (columns->property("activeColumn").toInt() == 0) { key(Qt::Key_Right); return; }
        if (!active || active->property("busy").toBool() || active->property("count").toInt() != childCount) return;
        if (far) { stage = 4; key(Qt::Key_End); return; }
        for (int i = 0; i < 2; ++i) {
            auto* row = visual(QStringLiteral("columnsRow-1-%1").arg(i));
            if (row && !row->property("isDirectory").toBool()) {
                stage = 4;
                if (!click(row)) fail("child file row unavailable");
                return;
            }
        }
        return;
    }
    if (stage == 4) {
        if (!active || active->property("selectedCount").toInt() != 1) return;
        if (!QMetaObject::invokeMethod(active, "selectedSourcesJson", Q_RETURN_ARG(QString, expectedSources))) {
            fail("missing FolderModel snapshot API"); return;
        }
        const auto sources = QJsonDocument::fromJson(expectedSources.toUtf8()).array();
        if (sources.size() != 1 || !sources.at(0).toObject().value("identity").isObject()) {
            fail("child selection has no admitted identity"); return;
        }
        expectedUri = sources.at(0).toObject().value("uri").toString();
        expectedLocation = active->property("location").toString();
        if (!expectedUri.endsWith(far ? "/folder/z-file10.txt" : "/folder/file10.txt") || expectedLocation.isEmpty()) {
            fail("fixture selected wrong source"); return;
        }
        openMenu(5); return;
    }
    const QStringList modes{"tree", "list", "icons", "tree", "columns"};
    if (stage == 5) {
        if (projection != 1) { chooseMode(modes.at(projection), 6); return; }
        if (!menu->property("opened").toBool()) return;
        auto* listChoice = root->findChild<QQuickItem*>("viewMode-list");
        if (!listChoice) { fail("missing keyboard List choice"); return; }
        if (!listChoice->hasActiveFocus()) {
            if (++arrows > menu->property("count").toInt() + 2) { fail("keyboard cannot reach List"); return; }
            key(Qt::Key_Down); return;
        }
        stage = 6;
        key(Qt::Key_Space); return;
    }
    if (stage == 6) {
        if (menu->property("visible").toBool() || model->property("busy").toBool()
            || model->property("sorting").toBool() || view->property("switching").toBool()
            || !view->property("pendingSelectionRestore").toString().isEmpty()) return;
        if (view->property("mode").toString() != modes.at(projection)) { fail("wrong projection"); return; }
        // Wait for the actual visible owner. A tree with rows but no selection is a failure,
        // not a condition to poll until the test's timeout hides which invariant broke.
        auto* tree = visual("treeViewport");
        if (modes.at(projection) == "tree" && (!tree || tree->property("count").toInt() != childCount)) return;
        if (modes.at(projection) == "columns"
            && (!columns || !active || active->property("busy").toBool()
                || active->property("refreshing").toBool() || active->property("sorting").toBool()
                || active->property("count").toInt() != childCount)) return;
        if (modes.at(projection) == "list" && !visual("listViewport")) return;
        if (modes.at(projection) == "icons" && !visual("gridViewport")) return;
        if (!model->property("error").toString().isEmpty()) { fail("listing failed"); return; }
        if (barrierProjection != projection) {
            barrierProjection = projection;
            barrierSerial = frameSerial;
            window->update();
            return;
        }
        if (frameSerial <= barrierSerial) { window->update(); return; }
        QVariant sources;
        if (!QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, sources))) {
            fail("missing actual view snapshot API"); return;
        }
        if (view->property("selectionCount").toInt() != 1
            || QJsonDocument::fromJson(sources.toString().toUtf8()) != QJsonDocument::fromJson(expectedSources.toUtf8())
            || model->property("location").toString() != expectedLocation) {
            qWarning() << "selection-handoff expected" << expectedSources << "actual" << sources
                << "view count" << view->property("selectionCount") << "location" << model->property("location");
            fail("active projection lost identity-bound child selection"); return;
        }
        if (tree && tree->property("currentUri").toString() != expectedUri) { fail("tree cursor changed source"); return; }
        if (columns && columns->property("currentUri").toString() != expectedUri) {
            fail("Columns cursor changed source"); return;
        }
        if (columns && far) {
            auto* viewport = visual("columnsList-0");
            auto* row = visual(QStringLiteral("columnsRow-0-%1").arg(columns->property("currentIndex").toInt()));
            if (!viewport || !row || !QRectF(0, 0, viewport->width(), viewport->height()).contains(
                    row->mapToItem(viewport, QPointF(row->width()/2, row->height()/2)))) {
                fail("imported far cursor is outside actual Columns viewport"); return;
            }
        }
        if (!tree && !columns) {
            QString cursorUri;
            if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, cursorUri),
                    Q_ARG(int, view->property("currentIndex").toInt())) || cursorUri != expectedUri) {
                fail("flat view cursor changed source"); return;
            }
        }
        ++projection;
        if (projection < modes.size()) { openMenu(5); return; }
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(891); return; }
            std::fprintf(stderr, "PASS: Columns child -> Tree -> List -> Icons -> Tree -> Columns preserves actual view identity selection and cursor\n");
            stage = 10;
            check();
        });
        return;
    }
}
