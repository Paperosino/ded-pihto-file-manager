// Actual selection, F2 and button input; independent disk/journal oracle lives in Python.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_BATCH_RENAME") == 1) {
    struct BatchProbe {
        int stage = 0, barrierStage = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 6200000;
        bool connected = false, dispatching = false, wakePending = false;
        QElapsedTimer deadline;
    };
    static BatchProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frame; }, Qt::QueuedConnection);
    }
    if (!p.wakePending && p.stage >= 0) {
        p.wakePending = true;
        QTimer::singleShot(20, this, [this] { p.wakePending = false; check(); });
    }
    if (p.dispatching || p.stage < 0) return;
    QScopedValueRollback<bool> dispatchGuard(p.dispatching, true);
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* batch = root->findChild<QObject*>("batchRenameModel");
    auto* dialog = root->findChild<QObject*>("batchRenameDialog");
    auto* field = root->findChild<QQuickItem*>("batchRenamePattern");
    auto* applyButton = root->findChild<QQuickItem*>("batchRenameApply");
    auto fail = [&](const char* reason) {
        qWarning() << "batch stage" << p.stage << reason << window->activeFocusItem()
                   << (batch ? batch->property("error") : QVariant())
                   << (batch ? batch->property("previewJson") : QVariant());
        p.stage = -1;
        QCoreApplication::exit(915);
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline"); return; }
    if (!view || !batch || !dialog || !field || !applyButton) { fail("missing controls"); return; }
    const auto home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../batch-fixture")
        || QFileInfo(m_output).absolutePath() != QFileInfo(home).absolutePath()) {
        fail("private batch fixture required"); return;
    }
    auto ready = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto pointer = [&](QQuickItem* item, Qt::MouseButton button, bool background = false) {
        if (!item || !item->isVisible() || !item->isEnabled() || !item->window()) return false;
        auto rect = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (rect.width() < 4 || rect.height() < 4) return false;
        const auto point = background ? rect.bottomRight() - QPointF(12, 12) : rect.center();
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(p.timestamp++); press.setTimestamp(p.timestamp++); release.setTimestamp(p.timestamp++);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    auto checkpoint = [&](const QString& suffix) {
        QFile marker(m_output + suffix);
        if (!marker.exists() && !marker.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
            fail("cannot create checkpoint"); return false;
        }
        return QFileInfo::exists(marker.fileName() + "-ok");
    };
    auto edit = [&](const QString& pattern) {
        key(Qt::Key_A, Qt::ControlModifier);
        QInputMethodEvent input;
        input.setCommitString(pattern);
        QCoreApplication::sendEvent(window, &input);
        if (field->property("text").toString() != pattern || applyButton->isEnabled())
            fail("draft did not invalidate the previous plan");
        else ++p.stage;
    };
    if (p.stage == 0) {
        if (!window->isActive() || !root->property("fontsReady").toBool()
            || model->property("busy").toBool() || model->property("count").toInt() != 3) return;
        key(Qt::Key_2, Qt::ControlModifier);
        ++p.stage; return;
    }
    if (!ready() || view->property("switching").toBool() || batch->property("busy").toBool()) return;
    const auto report = QJsonDocument::fromJson(batch->property("previewJson").toString().toUtf8()).object();
    switch (p.stage) {
    case 1: key(Qt::Key_A, Qt::ControlModifier); ++p.stage; return;
    case 2:
        if (view->property("selectionCount").toInt() != 3) { fail("selection"); return; }
        key(Qt::Key_F2); ++p.stage; return;
    case 3:
        if (!dialog->property("opened").toBool() || !field->hasActiveFocus()) return;
        if (!applyButton->isEnabled()) { fail("initial plan"); return; }
        edit("constant"); return;
    case 4:
        if (applyButton->isEnabled() || report["conflicts"].toInt() == 0) { fail("collision"); return; }
        edit("doc-{nn}"); return;
    case 5: {
        const auto rows = report["rows"].toArray();
        if (rows.size() != 3 || !applyButton->isEnabled()) { fail("preview"); return; }
        for (int i = 0; i < 3; ++i) {
            const auto row = rows[i].toObject();
            if (row["old"].toString() != QString("abc").mid(i, 1) + ".txt"
                || row["new"].toString() != QString("doc-0%1.txt").arg(i + 1)) {
                fail("display order"); return;
            }
        }
        if (!checkpoint(".preview")) return;
        if (!window->grabWindow().save(m_output + ".png")) { fail("frame"); return; }
        if (!pointer(applyButton, Qt::LeftButton)) { fail("apply"); return; }
        ++p.stage; return;
    }
    case 6:
        if (report["outcome"].toString() != "applied") { fail("apply outcome"); return; }
        if (!checkpoint(".applied")) return;
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_BATCH_KEY_UNDO") == 1) {
            if (!pointer(root->findChild<QQuickItem*>("batchRenameClose"), Qt::LeftButton)) {
                fail("close"); return;
            }
            p.stage = 8; return;
        }
        if (!pointer(root->findChild<QQuickItem*>("batchRenameUndo"), Qt::LeftButton)) {
            fail("undo"); return;
        }
        ++p.stage; return;
    case 8:
        if (dialog->property("visible").toBool() || !view->hasActiveFocus()) return;
        key(Qt::Key_Z, Qt::ControlModifier);
        p.stage = 7; return;
    case 7:
        if (report["outcome"].toString() != "undone" || batch->property("canUndo").toBool()) {
            fail("undo outcome"); return;
        }
        p.stage = -1;
        std::fprintf(stderr, "PASS: batch rename and undo\n");
        QCoreApplication::exit(0); return;
    }
    return;
}
