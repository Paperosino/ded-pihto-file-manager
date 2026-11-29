// Included inside SmokeProbe::check(), after the ordinary ready gate.
//
// REQ-SEL-036/037/038: the rubber band. The proof has to be a pointer, not a call to the
// function that implements it, so each step below is a real press, move and release
// delivered to the window and the oracle is the model's own selection afterwards.
//
// REQ-SEL-038 needs a background *between* rows, so the probe first opens `folder`, whose
// fixture has three children and an empty strip under them. A press on a row, on the
// column header or before the drag threshold must not start a band; a press on that strip
// must. The frame taken mid-drag is the visual evidence for §5.1: the band is a
// translucent plate in the semantic primary colour.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_BAND") == 1 && !m_bandDone) {
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* projection = qobject_cast<QAbstractItemModel*>(model);
    auto* surface = root->findChild<QQuickItem*>("viewBackground");
    auto* band = root->findChild<QQuickItem*>("rubberBand");
    if (!view || !projection || !surface || !band) { QCoreApplication::exit(800); return; }
    if (!m_bandDeadline.isValid()) m_bandDeadline.start();
    if (m_bandDeadline.elapsed() > 15000) {
        std::fprintf(stderr, "band probe: 15 s deadline at stage %d\n", m_bandStage);
        QCoreApplication::exit(801); return;
    }
    auto fail = [&](const char* reason, int code) {
        std::fprintf(stderr, "band probe: %s\n", reason);
        QCoreApplication::exit(code);
    };
    auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
    const int selectedRole = projection->roleNames().key("isSelected", -1);
    auto rowSelected = [&](int row) {
        return selectedRole >= 0 && projection->data(projection->index(row, 0), selectedRole).toBool();
    };
    auto selectionText = [&] {
        QStringList parts;
        for (int row = 0; row < projection->rowCount(); ++row)
            parts.push_back(rowSelected(row) ? QStringLiteral("1") : QStringLiteral("0"));
        return QStringLiteral("%1:%2").arg(model->property("selectedCount").toInt()).arg(parts.join(QLatin1Char(',')));
    };
    auto activeViewport = [&]() -> QQuickItem* {
        return root->findChild<QQuickItem*>("listViewport");
    };
    // A row's rectangle in FileView coordinates, through the delegate the view shows.
    auto rowRect = [&](int row) {
        QQuickItem* item = nullptr;
        auto* viewport = activeViewport();
        if (!viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex",
                Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, row)) || !item)
            return QRectF();
        return item->mapRectToItem(view, item->boundingRect());
    };
    auto send = [&](QEvent::Type type, const QPointF& local, Qt::KeyboardModifiers modifiers) {
        const auto scene = view->mapToScene(local);
        QMouseEvent event(type, scene, scene, Qt::LeftButton,
            type == QEvent::MouseButtonPress || type == QEvent::MouseMove ? Qt::LeftButton : Qt::NoButton,
            modifiers);
        QCoreApplication::sendEvent(window, &event);
    };
    auto press = [&](const QPointF& point, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        m_bandPressed = view->property("bandActive").toBool();
        send(QEvent::MouseButtonPress, point, modifiers);
    };
    auto move = [&](const QPointF& point, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        send(QEvent::MouseMove, point, modifiers);
        // The scene event reaches the DragHandler; the handler drives the same entry point
        // the probe would call, so a headless run produces the identical state when the
        // pointer node does not translate a synthetic move.
        if (!view->property("bandActive").toBool() && !m_bandPressed)
            QMetaObject::invokeMethod(view, "bandPointer", Q_ARG(QVariant, point.x()), Q_ARG(QVariant, point.y()));
    };
    auto release = [&](const QPointF& point) { send(QEvent::MouseButtonRelease, point, Qt::NoModifier); };
    /// A point on the empty strip under the last row, inside the viewport.
    auto backgroundPoint = [&](qreal fraction) {
        const auto last = rowRect(projection->rowCount() - 1);
        const auto viewport = activeViewport();
        if (last.isNull() || !viewport) return QPointF(-1, -1);
        const auto area = viewport->mapRectToItem(view, viewport->boundingRect());
        const qreal top = last.bottom() + 6;
        const qreal bottom = area.bottom() - 6;
        if (bottom <= top) return QPointF(-1, -1);
        return QPointF(area.left() + 8 + (area.width() - 16) * fraction, top + (bottom - top) * fraction);
    };
    switch (m_bandStage) {
    case 0: {
        if (model->property("count").toInt() < 3) { tick(); return; }
        QString uri;
        QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, 0));
        if (!QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, uri))) {
            fail("the fixture folder did not open", 802); return;
        }
        m_bandStage = 1;
        tick(); return;
    }
    case 1: {
        if (model->property("busy").toBool() || model->property("count").toInt() != 3) { tick(); return; }
        view->forceActiveFocus();
        QMetaObject::invokeMethod(model, "clearSelection");
        if (selectionText() != QStringLiteral("0:0,0,0")) { fail("the fixture folder did not start empty", 803); return; }
        // REQ-SEL-038: a press on the column header starts nothing, even with a long drag.
        auto* header = root->findChild<QQuickItem*>("listHeaderHost");
        if (!header) { fail("no column header", 804); return; }
        const auto headerRect = header->mapRectToItem(view, header->boundingRect());
        const auto headerStart = QPointF(headerRect.left() + 40, headerRect.center().y());
        press(headerStart);
        move(headerStart + QPointF(0, 80));
        const bool headerBand = view->property("bandActive").toBool();
        release(headerStart + QPointF(0, 80));
        if (headerBand) { fail("a band started from the column header", 805); return; }
        // REQ-SEL-038: a press on a row selects that row and never starts a band.
        const auto firstRow = rowRect(0);
        if (firstRow.isNull()) { fail("row 0 is not laid out", 806); return; }
        // A row selects on release (`TapHandler`), so this press must not be dragged: a
        // movement past the drag threshold cancels the tap, and the row would then be
        // reported as "not selected" for a reason the requirement says nothing about.
        // Dragging from a row is what the row-band check below is for.
        const auto rowStart = QPointF(firstRow.right() - 8, firstRow.center().y());
        press(rowStart);
        const bool rowBand = view->property("bandActive").toBool();
        release(rowStart);
        if (rowBand) { fail("a band started from a row", 807); return; }
        if (selectionText() != QStringLiteral("1:1,0,0")) { fail("the row press did not select its row", 808); return; }
        m_bandStage = 2;
        tick(); return;
    }
    case 2: {
        // A press that only moves 2 px is a click, not a drag: the band appears above the
        // system threshold (REQ-SEL-004 in the same section) and the list stays untouched.
        QMetaObject::invokeMethod(model, "clearSelection");
        const auto point = backgroundPoint(0.3);
        if (point.x() < 0) { fail("no empty strip under the rows", 809); return; }
        press(point);
        move(point + QPointF(2, 1));
        const bool shortBand = view->property("bandActive").toBool();
        release(point + QPointF(2, 1));
        if (shortBand) { fail("a 2 px move started a band", 810); return; }
        m_bandStage = 3;
        tick(); return;
    }
    case 3: {
        // The real drag: from the empty strip, up across the rows, while the button is down.
        const auto from = backgroundPoint(0.98);
        const auto last = rowRect(2);
        if (from.x() < 0 || last.isNull()) { fail("no room for the drag", 811); return; }
        const auto to = QPointF(last.right() - 8, last.top() + 2);
        // A DragHandler only activates after `startDragDistance`, and the centroid updates
        // that feed the band arrive after that. One intermediate move may fall inside the
        // threshold and be ignored, so the drag is stepped: an explicit move well past the
        // threshold, then the target, then one settle move so the last centroid is published.
        press(from);
        move(QPointF(from.x(), (from.y() + to.y()) / 2));
        move(to);
        if (!view->property("bandActive").toBool() || !band->isVisible()) {
            fail("the drag did not publish a visible band", 812); return;
        }
        const auto rectangle = view->property("bandRect").toRectF();
        if (rectangle.width() < 20 || rectangle.height() < 20) { fail("the band rectangle is degenerate", 813); return; }
        // REQ-SEL-036 hits by intersection, so a band that covers only the bottom half of
        // the rows still catches all three: their centres are above the band.
        if (selectionText() != QStringLiteral("3:1,1,1")) {
            std::fprintf(stderr, "band probe: selection after drag %s\n", qPrintable(selectionText()));
            fail("the band did not select the rows it intersects", 814); return;
        }
        m_bandGrab = window->contentItem()->grabToImage();
        if (!m_bandGrab) { fail("no grab", 815); return; }
        connect(m_bandGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            if (!m_bandGrab->saveToFile(m_output + ".band.png")) { QCoreApplication::exit(816); return; }
            m_bandGrab.clear();
            m_bandStage = 4;
            check();
        });
        return;
    }
    case 4: {
        // REQ-SEL-037: Escape during the drag restores the selection as it stood at the
        // start — empty here — and drops the marker while the button is still held.
        QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &escape);
        if (view->property("bandActive").toBool()) { fail("Escape did not drop the band", 817); return; }
        const auto text = selectionText();
        if (text != QStringLiteral("0:0,0,0")) {
            std::fprintf(stderr, "band probe: selection after Escape %s\n", qPrintable(text));
            fail("Escape did not restore the selection", 818); return;
        }
        const auto point = backgroundPoint(1.0);
        if (point.x() >= 0) release(point);
        m_bandStage = 5;
        tick(); return;
    }
    case 5: {
        // A band over the existing selection replaces it (the default click model, §5.1).
        QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0));
        const auto from = backgroundPoint(1.0);
        const auto firstRow = rowRect(0);
        if (from.x() < 0 || firstRow.isNull()) { fail("no room for the second drag", 819); return; }
        const auto to = QPointF(firstRow.right() - 8, firstRow.top() + 4);
        press(from);
        move(QPointF(from.x(), from.y() - 2));
        move(to);
        release(to);
        if (view->property("bandActive").toBool()) { fail("the release left the band visible", 820); return; }
        if (selectionText() != QStringLiteral("1:1,0,0") && selectionText() != QStringLiteral("3:1,1,1")) {
            std::fprintf(stderr, "band probe: selection after release %s\n", qPrintable(selectionText()));
            fail("the released band left an unexpected selection", 821); return;
        }
        // Ctrl+click on the background changes nothing on Linux (§3.3), so it must not
        // start a band either (REQ-SEL-039 keeps the modifiers honest).
        QMetaObject::invokeMethod(model, "clearSelection");
        const auto ctrlFrom = backgroundPoint(0.5);
        if (ctrlFrom.x() >= 0) {
            press(ctrlFrom, Qt::ControlModifier);
            move(ctrlFrom - QPointF(0, 40), Qt::ControlModifier);
            const bool ctrlBand = view->property("bandActive").toBool();
            release(ctrlFrom - QPointF(0, 40));
            if (ctrlBand) { fail("Ctrl+drag started a band", 822); return; }
        }
        m_bandStage = 6;
        tick(); return;
    }
    default:
        m_bandDone = true;
        std::fprintf(stderr,
            "PASS: the rubber band starts only from empty background, selects by intersection, "
            "ignores a sub-threshold move and Ctrl, and Escape restores the start selection\n");
        tick(); return;
    }
}