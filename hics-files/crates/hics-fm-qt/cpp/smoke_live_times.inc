// Separate real-filesystem clock acceptance. Never emits clockChanged or edits metadata.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_LIVE_TIMES") == 1) {
    struct LiveTimes {
        int stage = 0, resets = 0, payloadChanges = 0;
        QElapsedTimer bound;
        QPointer<QQuickItem> first, second, focus;
        QPersistentModelIndex selected;
        QString before, resumeBefore, exact;
        qreal scroll = 0;
        bool inactive = false, activeAgain = false;
    };
    static LiveTimes live;
    if (live.stage != 9) {
        if (!live.bound.isValid()) live.bound.start();
        auto fail = [&](const char* reason) {
            qWarning() << "live times stage" << live.stage << reason;
            QCoreApplication::exit(860);
        };
        if (live.bound.elapsed() > 55000) { fail("55s readiness/clock/activation bound"); return; }
        // Poll only UI readiness/current wall-clock conditions, never filesystem metadata.
        auto tick = [&] { QTimer::singleShot(50, this, &SmokeProbe::check); };
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !viewport || !projection) { fail("list view unavailable"); return; }
        auto rowFor = [&](const QString& name) {
            for (int row = 0; row < projection->rowCount(); ++row)
                if (projection->data(projection->index(row, 0), FolderModelShim::NameRole).toString()
                    .remove(QChar(0x2068)).remove(QChar(0x2069)) == name) return row;
            return -1;
        };
        auto label = [&](int index) -> QQuickItem* {
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index));
            return item ? item->findChild<QQuickItem*>("fileModified") : nullptr;
        };
        const int firstRow = rowFor(QStringLiteral("time-0040.txt"));
        const int secondRow = rowFor(QStringLiteral("time-0041.txt"));
        if (firstRow < 0 || secondRow < 0) { fail("real timestamp fixture absent"); return; }
        if (live.stage == 0) {
            view->setProperty("currentIndex", firstRow);
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, firstRow), Q_ARG(int, 0));
            view->forceActiveFocus();
            QQmlExpression scroll(qmlContext(viewport), viewport,
                "positionViewAtIndex(40, ListView.Beginning); forceLayout(); contentY += 7");
            scroll.evaluate();
            if (scroll.hasError()) { fail("cannot position nonzero scroll fixture"); return; }
            live.stage = 1; tick(); return;
        }
        if (live.stage == 1) {
            live.first = label(firstRow); live.second = label(secondRow);
            if (!live.first || !live.second || viewport->property("moving").toBool()) { tick(); return; }
            const auto start = qEnvironmentVariable("HICS_FM_TEST_TIME_START").toLongLong();
            if (QDateTime::currentSecsSinceEpoch() >= start + 10) { fail("startup missed pre-threshold headroom"); return; }
            live.before = live.first->property("text").toString();
            live.resumeBefore = live.second->property("text").toString();
            if (live.before.isEmpty() || live.before == QStringLiteral("—") || live.before != live.resumeBefore) {
                fail("expected two real under-one-minute labels"); return;
            }
            live.scroll = viewport->property("contentY").toDouble();
            live.focus = window->activeFocusItem();
            live.selected = projection->index(firstRow, 0);
            if (live.scroll <= 0 || !live.focus) { fail("scroll/focus setup missing"); return; }
            connect(projection, &QAbstractItemModel::modelReset, this, [] { ++live.resets; });
            connect(projection, &QAbstractItemModel::dataChanged, this,
                [](const QModelIndex&, const QModelIndex&, const QList<int>&) { ++live.payloadChanges; });
            connect(qGuiApp, &QGuiApplication::applicationStateChanged, this, [](Qt::ApplicationState state) {
                if ((live.stage == 3 || live.stage == 4) && state != Qt::ApplicationActive) live.inactive = true;
                if (live.inactive && state == Qt::ApplicationActive) live.activeAgain = true;
            });
            FormatHelper formatter;
            const auto index = projection->index(firstRow, 0);
            live.exact = formatter.exactTimeText(projection->data(index, FolderModelShim::ModifiedTextRole).toString(),
                projection->data(index, FolderModelShim::ModifiedNsecRole).toUInt());
            const auto point = live.first->mapToScene(QPointF(live.first->width() / 2, live.first->height() / 2));
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &move);
            live.stage = 10;
            qWarning() << "LIVE_TIMES ready: immutable filesystem timestamps; waiting for actual 30s timer";
            tick(); return;
        }
        auto stable = [&] {
            return live.selected.isValid() && live.selected.row() == firstRow
                && projection->data(live.selected, FolderModelShim::SelectedRole).toBool()
                && model->property("selectedCount").toInt() == 1
                && view->property("currentIndex").toInt() == firstRow
                && qAbs(viewport->property("contentY").toDouble() - live.scroll) < 0.5
                && !live.resets && !live.payloadChanges;
        };
        if (!stable()) { fail("timer/activation changed model, selection, cursor or scroll"); return; }
        if (live.stage == 10) {
            bool found = false;
            QList<QQuickItem*> pending{window->contentItem()};
            while (!pending.isEmpty()) {
                auto* item = pending.takeLast();
                if (item->isVisible() && item->property("text").toString() == live.exact
                    && item->mapRectToScene(item->boundingRect()).intersects(QRectF(0, 0, window->width(), window->height()))) found = true;
                for (auto* child : item->childItems()) pending.push_back(child);
            }
            if (!found) { tick(); return; }
            if (!live.exact.contains(QStringLiteral("123456789")) || !live.exact.contains(QStringLiteral("UTC"))) {
                fail("real hover tooltip lost nanoseconds/offset"); return;
            }
            qWarning() << "PASS real pointer hover: visible exact local timestamp tooltip with nanoseconds and UTC offset";
            const QPointF point(1, 1);
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &move);
            live.stage = 2;
            tick(); return;
        }
        if (live.stage == 2) {
            if (window->activeFocusItem() != live.focus) { fail("timer changed keyboard focus"); return; }
            if (live.first->property("text").toString() == live.before) { tick(); return; }
            if (live.bound.elapsed() < 20000 || live.second->property("text").toString() != live.resumeBefore) {
                fail("first threshold changed outside expected real timer window"); return;
            }
            qWarning() << "PASS live timer: real mtime crossed 60s; label changed without model payload/reset; selection/focus/nonzero scroll retained";
            live.stage = 3;
            window->hide();
            tick(); return;
        }
        if (live.stage == 3) {
            if (QDateTime::currentSecsSinceEpoch() < qEnvironmentVariable("HICS_FM_TEST_TIME_START").toLongLong() + 42) { tick(); return; }
            if (!live.inactive) { fail("QPA did not produce real inactive application state on hide"); return; }
            if (live.second->property("text").toString() != live.resumeBefore) { fail("second label already changed before activation"); return; }
            live.stage = 4;
            window->show(); window->requestActivate();
            tick(); return;
        }
        if (live.stage == 4) {
            if (!live.activeAgain || live.second->property("text").toString() == live.resumeBefore) { tick(); return; }
            if (window->activeFocusItem() != live.focus) { fail("resume lost keyboard focus"); return; }
            qWarning() << "PASS live resume: actual inactive/active transition refreshed second real threshold before next 30s timer";
            live.stage = 9;
            tick(); return;
        }
    }
}
