// Connected SEL-028/031 route. Controlled mutations below are explicitly labelled;
// mouse/key events are delivered to the real root, never directly to QML actions.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_CONTEXT") == 1) {
    static int stage = 0, modeIndex = 0;
    static bool dispatching = false, framesConnected = false;
    static QElapsedTimer deadline;
    static quint64 frame = 0, barrier = 0;
    static int barrierStage = -1, barrierMode = -1;
    static QString sourceA, sourceB, frozenDialog;
    static QPointF clearButtonPoint;
    const QStringList modes{"tree", "columns", "list", "icons", "gallery", "list"};
    if (!deadline.isValid()) deadline.start();
    if (!framesConnected) {
        framesConnected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "selection-context stage=%d mode=%d: %s\n", stage, modeIndex, why);
        stage = -1; QCoreApplication::exit(898);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 30000) { fail("deadline waiting for connected selection"); return; }
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* menu = root->findChild<QObject*>("viewMenu");
    auto* filter = root->findChild<QObject*>("filterBar");
    auto* needle = filter ? filter->findChild<QQuickItem*>("filterNeedle") : nullptr;
    if (!view || !menu || !needle) { fail("missing connected controls"); return; }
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
        const QPointF point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        static ulong timestamp = 920000;
        timestamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, modifiers);
            event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto itemAt = [](QObject* viewport, int index) -> QQuickItem* {
        QQuickItem* result = nullptr;
        if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, result), Q_ARG(int, index));
        return result;
    };
    auto rowUri = [](QQuickItem* row) {
        if (!row) return QString();
        if (row->property("entryUri").isValid()) return row->property("entryUri").toString();
        const auto data = row->property("modelData");
        return data.canConvert<QJSValue>() ? data.value<QJSValue>().property("uri").toString()
            : data.toMap().value("uri").toString();
    };
    // Resolve only the live Loader and its current index-addressed delegate. No
    // childItems scan: pooled delegates must never satisfy the selected assertion.
    auto currentRow = [&](const QString& suffix, QQuickItem* owner = nullptr) -> QQuickItem* {
        if (!owner) owner = view;
        auto* loader = owner->findChild<QObject*>("activeViewLoader");
        auto* projection = loader ? object(loader->property("item")) : nullptr;
        if (!projection) return nullptr;
        const QString mode = owner->property("mode").toString();
        QObject* viewport = nullptr;
        if (mode == "tree") viewport = projection;
        else if (mode == "columns") {
            auto* columns = projection->findChild<QObject*>("columnsViewport");
            const int column = projection->property("activeColumn").toInt();
            auto* card = itemAt(columns, column);
            if (!card || card->property("index").toInt() != column) return nullptr;
            viewport = card->findChild<QObject*>(qPrintable(QStringLiteral("columnsList-%1").arg(column)));
        } else if (mode == "gallery") viewport = projection->findChild<QObject*>("galleryRibbon");
        else viewport = object(projection->property("viewport"));
        if (!viewport) return nullptr;
        for (int index = 0; index < viewport->property("count").toInt(); ++index) {
            auto* row = itemAt(viewport, index);
            if (row && row->property("index").toInt() == index && rowUri(row).endsWith(suffix)) return row;
        }
        return nullptr;
    };
    auto selected = [](QQuickItem* row) {
        return row && (row->property("isSelected").isValid() ? row->property("isSelected").toBool() : row->property("selected").toBool());
    };
    auto sources = [&] {
        QVariant result;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, result));
        return result.toString();
    };
    auto same = [](const QString& a, const QString& b) {
        return QJsonDocument::fromJson(a.toUtf8()) == QJsonDocument::fromJson(b.toUtf8());
    };
    auto counts = [&](int visible, int retained) {
        return view->property("selectionCount").toInt() == visible
            && view->property("retainedSelectionCount").isValid()
            && view->property("retainedSelectionCount").toInt() == retained;
    };
    if (stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../selection-context-fixture")) { fail("not owned fixture"); return; }
        if (view->property("mode").toString() != "list") { fail("fixture must start in List"); return; }
        auto* a = currentRow("/file2.txt");
        if (!a || !readyFrame()) return;
        stage = 1; if (!click(a)) fail("cannot click current A"); return;
    }
    if (stage == 1) {
        if (!counts(1, 1) || !selected(currentRow("/file2.txt"))) { fail("A click did not select actual row"); return; }
        sourceA = sources();
        stage = 2; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (stage == 2) {
        if (!needle->hasActiveFocus()) return;
        stage = 3;
        for (const auto character : QStringLiteral("file10")) key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
        return;
    }
    if (stage == 3) {
        if (model->property("count").toInt() != 1 || !readyFrame()) return;
        if (!counts(0, 1) || sources() != "[]") { fail("hidden A became command target or was forgotten"); return; }
        auto* b = currentRow("/file10.txt"); if (!b) return;
        stage = 4; if (!click(b, Qt::ControlModifier)) fail("cannot Ctrl-add B"); return;
    }
    if (stage == 4 || stage == 7) {
        if (!readyFrame()) return;
        if (!counts(1, 2) || !selected(currentRow("/file10.txt"))) { fail("visible B and retained A union differs"); return; }
        const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
        if (actual.size() != 1 || !actual[0].toObject().value("uri").toString().endsWith("/file10.txt")) { fail("operation view includes hidden A"); return; }
        if (sourceB.isEmpty()) sourceB = sources();
        else if (!same(sourceB, sources())) { fail("mode handoff changed frozen B receipt"); return; }
        auto* notice = root->findChild<QQuickItem*>("retainedSelectionNotice");
        if (!notice || !notice->isVisible() || notice->property("text").toString().isEmpty()) { fail("off-projection selection has no explanation"); return; }
        if (modeIndex < modes.size()) {
            stage = 5; if (!click(root->findChild<QQuickItem*>("viewButton"))) fail("view menu unavailable"); return;
        }
        stage = 20; key(Qt::Key_K, Qt::ControlModifier); key(Qt::Key_Escape); return;
    }
    if (stage == 5) {
        if (!menu->property("opened").toBool()) return;
        stage = 6;
        if (!click(root->findChild<QQuickItem*>(qPrintable("viewMode-" + modes[modeIndex])))) fail("mode control unavailable"); return;
    }
    if (stage == 6) {
        if (menu->property("visible").toBool() || view->property("mode").toString() != modes[modeIndex]) return;
        if (!currentRow("/file10.txt")) return;
        ++modeIndex; stage = 7; return;
    }
    if (stage == 20) {
        if (model->property("count").toInt() != 3 || !readyFrame()) return;
        if (!counts(2, 2) || !selected(currentRow("/file2.txt")) || !selected(currentRow("/file10.txt"))) {
            fail("clearing filter failed to restore both actual selected delegates"); return;
        }
        QJsonArray expected = QJsonDocument::fromJson(sourceA.toUtf8()).array();
        for (const auto source : QJsonDocument::fromJson(sourceB.toUtf8()).array()) expected.append(source);
        const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
        if (actual.size() != 2 || !actual.contains(expected[0]) || !actual.contains(expected[1])) {
            fail("clearing filter refreshed or lost original receipts"); return;
        }
        stage = 21; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (stage == 21) {
        if (!needle->hasActiveFocus()) return;
        stage = 22;
        for (const auto character : QStringLiteral("file10")) key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
        return;
    }
    if (stage == 22) {
        if (model->property("count").toInt() != 1 || !readyFrame()) return;
        if (!counts(1, 2) || !same(sources(), sourceB)) { fail("refilter lost visible-only receipt"); return; }
        stage = 8; if (!click(root->findChild<QQuickItem*>("copyToButton"))) fail("Copy to unavailable"); return;
    }
    if (stage == 8) {
        auto* dialog = root->findChild<QObject*>("copyDialog");
        if (!dialog || !dialog->property("opened").toBool()) return;
        frozenDialog = dialog->property("sourcesJson").toString();
        if (!same(frozenDialog, sourceB)) { fail("dialog captured nonvisible targets"); return; }
        // Controlled concurrency injection: selection changes while the modal is
        // open. This is not presented as an ordinary pointer path through a modal.
        stage = 9;
        if (!QMetaObject::invokeMethod(model, "clearSelection")) fail("controlled selection mutation unavailable");
        return;
    }
    if (stage == 9) {
        auto* dialog = root->findChild<QObject*>("copyDialog");
        if (!counts(0, 0) || !same(dialog->property("sourcesJson").toString(), frozenDialog)) { fail("dialog receipt changed with selection"); return; }
        stage = 10; key(Qt::Key_Escape); return;
    }
    if (stage == 10) {
        if (root->findChild<QObject*>("copyDialog")->property("visible").toBool()) return;
        stage = 11; key(Qt::Key_K, Qt::ControlModifier); key(Qt::Key_Escape); return;
    }
    if (stage == 11) {
        if (model->property("count").toInt() != 3 || !readyFrame()) return;
        if (!counts(0, 0)) { fail("cleared context resurrected hidden A"); return; }
        auto* a = currentRow("/file2.txt"); if (!a) return;
        stage = 12; if (!click(a)) fail("cannot select primary A for isolation"); return;
    }
    if (stage == 12) {
        if (!counts(1, 1) || !same(sources(), sourceA)) { fail("primary A receipt changed"); return; }
        stage = 13; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
    }
    if (stage == 13) {
        auto* second = root->findChild<QQuickItem*>("folderViewSecondary");
        if (!second) return;
        auto* secondaryModel = object(second->property("activeDirectoryModel"));
        if (!secondaryModel || secondaryModel->property("busy").toBool()
            || secondaryModel->property("refreshing").toBool() || secondaryModel->property("sorting").toBool()) return;
        auto* b = currentRow("/file10.txt", second);
        if (!b || !readyFrame()) return;
        stage = 14; if (!click(b)) fail("cannot select secondary B"); return;
    }
    if (stage == 14) {
        auto* second = root->findChild<QQuickItem*>("folderViewSecondary");
        if (!second || !readyFrame()) return;
        QVariant secondarySources;
        QMetaObject::invokeMethod(second, "selectionSourcesJson", Q_RETURN_ARG(QVariant, secondarySources));
        if (!counts(1, 1) || !same(sources(), sourceA) || !selected(currentRow("/file2.txt"))
            || second->property("selectionCount").toInt() != 1
            || second->property("retainedSelectionCount").toInt() != 1
            || !same(secondarySources.toString(), sourceB) || !selected(currentRow("/file10.txt", second))) {
            fail("two panel contexts are not isolated"); return;
        }
        if (!root->property("secondaryActive").toBool()
            || object(root->property("selectionStatusView")) != second) {
            fail("selection HUD does not target the active secondary panel"); return;
        }
        auto* button = root->findChild<QQuickItem*>("clearAllSelectionButton");
        if (!button || !button->isVisible() || !button->isEnabled()) { fail("active-pane Clear all unavailable"); return; }
        clearButtonPoint = button->mapToScene(QPointF(button->width()/2, button->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(clearButtonPoint)) {
            fail("active-pane Clear all outside window"); return;
        }
        stage = 15;
        QMouseEvent move(QEvent::MouseMove, clearButtonPoint, clearButtonPoint, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, clearButtonPoint, clearButtonPoint, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        move.setTimestamp(940000); press.setTimestamp(940001);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press);
        return;
    }
    if (stage == 15) {
        auto* button = root->findChild<QQuickItem*>("clearAllSelectionButton");
        if (!button || !button->property("down").isValid() || !button->property("down").toBool()) {
            fail("physical Clear all press did not reach the ToolButton"); return;
        }
        stage = 16;
        QMouseEvent release(QEvent::MouseButtonRelease, clearButtonPoint, clearButtonPoint, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        release.setTimestamp(940002); QCoreApplication::sendEvent(window, &release);
        return;
    }
    if (stage == 16) {
        if (!readyFrame()) return;
        auto* second = root->findChild<QQuickItem*>("folderViewSecondary");
        auto* notice = root->findChild<QQuickItem*>("retainedSelectionNotice");
        auto* button = root->findChild<QQuickItem*>("clearAllSelectionButton");
        QVariant secondarySources;
        if (second) QMetaObject::invokeMethod(second, "selectionSourcesJson", Q_RETURN_ARG(QVariant, secondarySources));
        if (!second || !root->property("secondaryActive").toBool()
            || object(root->property("selectionStatusView")) != second
            || second->property("selectionCount").toInt() != 0
            || second->property("retainedSelectionCount").toInt() != 0
            || secondarySources.toString() != "[]" || selected(currentRow("/file10.txt", second))
            || !counts(1, 1) || !same(sources(), sourceA) || !selected(currentRow("/file2.txt"))
            || !notice || notice->isVisible() || !button || (button->isVisible() && button->isEnabled())) {
            fail("active-pane Clear all changed primary A or left secondary selection/HUD stale"); return;
        }
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(899); return; }
            std::fprintf(stderr, "PASS: shared selection hidden A then Ctrl-add B; Tree Columns List Icons Gallery current delegates; visible-only frozen operation dialog; clear no resurrection; two panels isolated; physical active-pane HUD clear preserves primary\n");
            QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
