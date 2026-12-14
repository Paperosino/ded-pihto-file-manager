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
    static DirectoryReadProbe duringDrag;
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
    const bool bandTrace = qEnvironmentVariableIntValue("HICS_FM_BAND_TRACE") == 1;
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
    auto fail = [&](const char* reason, int code) {
        const auto* handler = root->findChild<QObject*>("rubberBandDrag");
        const auto rect = view->property("bandRect").toRectF();
        std::fprintf(stderr,
            "band probe: %s (stage=%d step=%d handlerActive=%d active=%d available=%d rect=(%.1f,%.1f,%.1f,%.1f))\n",
            reason, m_bandStage, m_bandDragStep,
            handler ? static_cast<int>(handler->property("active").toBool()) : -1,
            static_cast<int>(view->property("bandActive").toBool()),
            static_cast<int>(view->property("bandAvailable").toBool()),
            rect.x(), rect.y(), rect.width(), rect.height());
        std::fprintf(stderr, "band selection: %s\n", qPrintable(selectionText()));
        auto* viewport = activeViewport();
        if (viewport) std::fprintf(stderr, "band viewport: origin=(%.1f,%.1f) content=(%.1f,%.1f)\n",
            viewport->mapToItem(view, QPointF()).x(), viewport->mapToItem(view, QPointF()).y(),
            viewport->property("contentX").toReal(), viewport->property("contentY").toReal());
        for (int row = 0; row < projection->rowCount(); ++row) {
            const auto r = rowRect(row);
            std::fprintf(stderr, "band row %d viewRect=(%.1f,%.1f,%.1f,%.1f)\n",
                row, r.x(), r.y(), r.width(), r.height());
        }
        QCoreApplication::exit(code);
    };
    static ulong bandStamp = 1;
    auto send = [&](QEvent::Type type, const QPointF& local, Qt::KeyboardModifiers modifiers) {
        const auto scene = view->mapToScene(local);
        const auto button = type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton;
        QMouseEvent event(type, scene, scene, button,
            type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton, modifiers);
        event.setTimestamp(bandStamp++);
        QCoreApplication::sendEvent(window, &event);
        if (bandTrace) std::fprintf(stderr, "band event: type=%d pos=(%.1f,%.1f) active=%d selection=%s\n",
            static_cast<int>(type), local.x(), local.y(),
            static_cast<int>(view->property("bandActive").toBool()), qPrintable(selectionText()));
    };
    auto press = [&](const QPointF& point, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        send(QEvent::MouseButtonPress, point, modifiers);
    };
    auto move = [&](const QPointF& point, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        send(QEvent::MouseMove, point, modifiers);
    };
    auto release = [&](const QPointF& point, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        send(QEvent::MouseButtonRelease, point, modifiers);
    };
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
        // The row's own press: the left part of the row is the name cell, which the
        // delegate owns. The far right of a row may sit past the last column.
        const auto rowStart = QPointF(firstRow.left() + 120, firstRow.top() + firstRow.height() / 2);
        if (bandTrace) std::fprintf(stderr, "band step: row 0 rect=(%.1f,%.1f,%.1f,%.1f) press at (%.1f,%.1f)\n",
            firstRow.x(), firstRow.y(), firstRow.width(), firstRow.height(), rowStart.x(), rowStart.y());
        press(rowStart);
        const bool rowBand = view->property("bandActive").toBool();
        release(rowStart);
        if (bandTrace) std::fprintf(stderr, "band step: after row click selection=%s\n", qPrintable(selectionText()));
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
        if (bandTrace) std::fprintf(stderr, "band diag: bg point=(%.1f,%.1f) view=(%.1f,%.1fx%.1f) surface=enabled %d\n",
            point.x(), point.y(),
            view->mapToScene(QPointF(0,0)).x(), view->width(), view->height(),
            static_cast<int>(view->property("enabled").toBool()));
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
        // Independent pointer samples, with a broad rectangle across all three rows.
        // Do not seed selection here: this gesture must keep the empty baseline left by
        // the sub-threshold click, and Escape below must restore that exact baseline.
        const auto from = backgroundPoint(0.9);
        const auto first = rowRect(0);
        if (from.x() < 0 || first.isNull()) { fail("no room for the drag", 811); return; }
        const auto to = QPointF(first.left() + 8, first.top() + 2);
        if (m_bandDragStep == 0) {
            if (selectionText() != QStringLiteral("0:0,0,0")) {
                fail("the real drag did not start from the unchanged empty baseline", 827); return;
            }
            if (!duringDrag.start(QDir::homePath() + "/folder")) { fail("band watch", 828); return; }
            press(from);
            ++m_bandDragStep;
            tick(); return;
        }
        if (m_bandDragStep == 1) {
            // The move that crosses `startDragDistance`: it activates the handler, which
            // anchors the band at the press position.
            move(QPointF(from.x(), (from.y() + to.y()) / 2));
            ++m_bandDragStep;
            tick(); return;
        }
        if (m_bandDragStep == 2) {
            move(to);
            ++m_bandDragStep;
            tick(); return;
        }
        // Keep the ordinary deadline alive while waiting for the asynchronous grab.
        if (m_bandDragStep == 4) { tick(); return; }
        if (!view->property("bandActive").toBool() || !band->isVisible()) {
            fail("the drag did not publish a visible band", 812); return;
        }
        const auto rectangle = view->property("bandRect").toRectF();
        if (rectangle.width() < 20 || rectangle.height() < 20) { fail("the band rectangle is degenerate", 813); return; }
        if (selectionText() != QStringLiteral("3:1,1,1")) {
            std::fprintf(stderr, "band probe: selection after drag %s\n", qPrintable(selectionText()));
            fail("the band did not select the rows it intersects", 814); return;
        }
        m_bandGrab = window->contentItem()->grabToImage();
        if (!m_bandGrab) { fail("no grab", 815); return; }
        m_bandDragStep = 4;
        connect(m_bandGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            if (!m_bandGrab->saveToFile(m_output + ".band.png")) { QCoreApplication::exit(816); return; }
            m_bandGrab.clear();
            m_bandStage = 4;
            m_bandDragStep = 0;
        });
        tick(); return;
    }

    case 4: {
        // Escape while the physical button is held must restore the original snapshot;
        // its later release must not commit the cancelled hit set again.
        if (m_bandDragStep == 0) {
            QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &escape);
        } else if (m_bandDragStep == 1) {
            const auto first = rowRect(0);
            release(QPointF(first.left() + 8, first.top() + 2));
        }
        if (view->property("bandActive").toBool() || band->isVisible()) {
            fail("Escape or the later release left the band visible", 817); return;
        }
        if (selectionText() != QStringLiteral("0:0,0,0")) {
            fail("Escape or the later release did not preserve the original selection", 818); return;
        }
        if (++m_bandDragStep < 3) { tick(); return; }
        m_bandStage = 5;
        m_bandDragStep = 0;
        tick(); return;
    }
    case 5:
    case 6:
    case 7:
    case 8:
    case 9: {
        // Replace, Ctrl-add-at-release, Shift-add-from-start, then ignored Alt/Meta.
        // Only baseline setup uses the model API; every tested change comes from input.
        const Qt::KeyboardModifiers modifiers = m_bandStage == 6 ? Qt::ControlModifier
            : m_bandStage == 7 ? Qt::ShiftModifier
            : m_bandStage == 8 ? Qt::AltModifier
            : m_bandStage == 9 ? Qt::MetaModifier : Qt::NoModifier;
        const bool ignored = m_bandStage >= 8;
        const auto from = backgroundPoint(0.9);
        const auto last = rowRect(2);
        if (from.x() < 0 || last.isNull()) { fail("no room for the narrow drag", 819); return; }
        // Intersect just the bottom quarter of row 2. No row centre lies inside:
        // replacing rectangle intersection with centre inclusion must fail this oracle.
        const auto to = QPointF(last.left() + 8, last.bottom() - last.height() / 4);
        const auto expectedRect = QRectF(from, to).normalized();
        if (!expectedRect.intersects(last) || expectedRect.contains(last.center())
            || expectedRect.intersects(rowRect(0)) || expectedRect.intersects(rowRect(1))) {
            fail("narrow fixture geometry does not discriminate intersection from centres", 823); return;
        }
        if (m_bandDragStep == 0) {
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0));
            if (selectionText() != QStringLiteral("1:1,0,0")) { fail("cannot establish modifier baseline", 824); return; }
            press(from, modifiers);
        } else if (m_bandDragStep == 1) {
            move(QPointF(from.x(), (from.y() + to.y()) / 2), modifiers);
        } else if (m_bandDragStep == 2) {
            move(to, modifiers);
        } else if (m_bandDragStep == 3) {
            if (view->property("bandActive").toBool() == ignored || band->isVisible() == ignored) {
                qWarning()<<"band state"<<view->property("bandCancelled")<<view->property("band")<<view->property("newFolderEditing");
                fail("modifier drag has the wrong band visibility", 825); return;
            }
            const auto expected = m_bandStage == 5 ? QStringLiteral("1:0,0,1")
                : m_bandStage == 7 ? QStringLiteral("2:1,0,1") : QStringLiteral("1:1,0,0");
            if (selectionText() != expected) {
                fail("live modifier selection differs from the specified baseline/hits", 826); return;
            }
            release(to, modifiers);
        } else {
            if (view->property("bandActive").toBool() || band->isVisible()) {
                fail("the release left the band visible", 820); return;
            }
            const auto expected = ignored ? QStringLiteral("1:1,0,0")
                : m_bandStage == 5 ? QStringLiteral("1:0,0,1") : QStringLiteral("2:1,0,1");
            if (selectionText() != expected) {
                fail("released modifier selection differs from the exact expected set", 821); return;
            }
            ++m_bandStage;
            m_bandDragStep = 0;
            tick(); return;
        }
        ++m_bandDragStep;
        tick(); return;
    }
    default:
        if (!duringDrag.quiet()) { fail("directory or child read during band", 829); return; }
        m_bandDone = true;
        std::fprintf(stderr,
            "PASS: rubber band background/header/row/threshold, intersection without centres, "
            "replace, Ctrl/Shift add, ignored Alt/Meta, release and Escape restoration\n");
        tick(); return;
    }
}
