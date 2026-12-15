// REQ-VIEW-031: actual root, actual pointer input, independently measured column gap.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_HEADER_GEOMETRY") == 1) {
    static int stage = 0, startWidth = 0, originalWindowWidth = 0, fitted = 0;
    static bool dispatching = false;
    static QPointF pressInHeader;
    static QString parentLocation, childLocation;
    static int childWidth = 0, childDelta = 0;
    static QString resizeSelection;
    static bool monitoringResize = false;
    static double centreBeforeResize = 0;
    static QElapsedTimer lifetime;
    static bool observingFrames = false;
    static quint64 frameSerial = 0, barrierSerial = 0;
    static int barrierStage = -1;
    static QString horizontalWidths, horizontalSelection;
    static QPointF horizontalPress, horizontalTarget;
    static double horizontalStartX = 0;
    const bool rtlHeader = QGuiApplication::layoutDirection() == Qt::RightToLeft;
    const bool horizontalProbe = qEnvironmentVariableIntValue("HICS_FM_SMOKE_HEADER_HORIZONTAL") == 1;
    if (!observingFrames) {
        observingFrames = true;
        // frameSwapped may originate on the render thread; keep the counter and check()
        // on this probe's GUI thread, including direct model-signal re-entry.
        connect(window, &QQuickWindow::frameSwapped, this, [] {
            ++frameSerial;
        }, Qt::QueuedConnection);
    }
    if (!lifetime.isValid()) lifetime.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "header-geometry stage=%d: %s\n", stage, why);
        QCoreApplication::exit(880);
    };
    if (lifetime.elapsed() > (horizontalProbe ? 40000 : 20000)) { fail("timeout"); return; }
    if (stage == -1) return;
    if (stage == 20) { QCoreApplication::exit(0); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* header = root->findChild<QQuickItem*>("listHeaderHost");
    auto* handleItem = header ? header->findChild<QQuickItem*>("sizeResizeHandle") : nullptr;
    auto* size = header ? header->findChild<QQuickItem*>("headerSizeSlot") : nullptr;
    auto* modified = header ? header->findChild<QQuickItem*>("headerModifiedSlot") : nullptr;
    auto* menu = root->findChild<QObject*>("viewMenu");
    if (!view || !header || !handleItem || !size || !modified || !menu) { fail("missing actual header/menu"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("sorting").toBool()) return;
    auto* area = static_cast<QQuickItem*>(nullptr);
    for (auto* child : handleItem->childItems())
        if (child->metaObject()->indexOfProperty("startX") >= 0) { area = child; break; }
    const bool heldStage = (stage >= 3 && stage <= 7) || stage == 10 || stage == 14;
    if (heldStage && (!area || !area->property("pressed").toBool() || window->mouseGrabberItem() != area)) {
        auto* grabber = window->mouseGrabberItem();
        std::fprintf(stderr, "header-grab-lost stage=%d areaPressed=%d grabber=%s name=%s\n", stage,
            area ? area->property("pressed").toBool() : false,
            grabber ? grabber->metaObject()->className() : "<none>", grabber ? qPrintable(grabber->objectName()) : "<none>");
        fail("resize gesture lost its mouse grab before release"); return;
    }
    auto selectionUnchanged = [&] {
        if (!monitoringResize) return true;
        QString selected;
        QQmlExpression bandState(qmlContext(view), view, QStringLiteral("band !== null || bandActive"));
        const bool band = bandState.evaluate().toBool();
        if (bandState.hasError() || band || !QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, selected))
            || selected != resizeSelection) {
            std::fprintf(stderr, "header-selection stage=%d band=%d expected=%s observed=%s\n", stage, band,
                qPrintable(resizeSelection), qPrintable(selected));
            return false;
        }
        return true;
    };
    if (!selectionUnchanged()) { fail("header resize changed selection or started rubber band"); return; }
    const bool verbose = qEnvironmentVariableIntValue("HICS_FM_SMOKE_VERBOSE") == 1;
    auto trace = [&](const char* where, int expected = -1, bool force = false) {
        if (!verbose && !force) return;
        QString stored;
        const bool readable = QMetaObject::invokeMethod(model, "columnWidthsJson", Q_RETURN_ARG(QString, stored));
        const auto handleScene = handleItem->mapToScene(QPointF());
        std::fprintf(stderr, "header-trace %s stage=%d expected=%d header=%d view=%d model=%s handleScene=(%.3f,%.3f) handleLocal=(%.3f,%.3f) area=%d pressed=%d mouse=(%.3f,%.3f) start=(%.3f,%d)\n",
            where, stage, expected, header->property("sizeWidth").toInt(), view->property("sizeColumnWidth").toInt(),
            readable ? qPrintable(stored) : "<unreadable>", handleScene.x(), handleScene.y(), handleItem->x(), handleItem->y(),
            area != nullptr, area ? area->property("pressed").toBool() : false,
            area ? area->property("mouseX").toDouble() : 0, area ? area->property("mouseY").toDouble() : 0,
            area ? area->property("startX").toDouble() : 0, area ? area->property("startWidth").toInt() : 0);
        auto* band = root->findChild<QObject*>("rubberBandDrag");
        auto* grabber = window->mouseGrabberItem();
        std::fprintf(stderr, "header-grab %s stage=%d keep=%d grabber=%s name=%s rubberBandActive=%d\n", where, stage,
            area ? area->keepMouseGrab() : false, grabber ? grabber->metaObject()->className() : "<none>",
            grabber ? qPrintable(grabber->objectName()) : "<none>", band ? band->property("active").toBool() : false);
    };
    auto send = [&](QEvent::Type type, const QPointF& point, Qt::MouseButtons buttons, ulong advance = 1000) {
        QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                          buttons, Qt::NoModifier);
        static ulong stamp = 300000;
        // Normal gestures are spaced apart; the deliberate double-click below uses
        // short intervals and the same timestamp for second press + double-click.
        event.setTimestamp(stamp += advance);
        if (verbose) std::fprintf(stderr, "header-input stage=%d type=%d scene=(%.3f,%.3f) header=(%.3f,%.3f) buttons=%d timestamp=%llu\n",
            stage, int(type), point.x(), point.y(), header->mapFromScene(point).x(), header->mapFromScene(point).y(), int(buttons), static_cast<unsigned long long>(event.timestamp()));
        trace("before-event");
        QCoreApplication::sendEvent(window, &event);
        trace("after-event");
        if (!selectionUnchanged()) fail("header resize event changed selection or started rubber band");
    };
    auto click = [&](const char* name) {
        auto* item = root->findChild<QQuickItem*>(name);
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, point, Qt::NoButton);
        return true;
    };
    auto geometry = [&] {
        // No copy of the product binding: measure both cell edges in world coordinates.
        const double left = rtlHeader ? modified->mapToScene(QPointF(modified->width(), 0)).x() : size->mapToScene(QPointF(size->width(), size->height()/2)).x();
        const double right = rtlHeader ? size->mapToScene(QPointF()).x() : modified->mapToScene(QPointF(0, modified->height()/2)).x();
        const double centre = handleItem->mapToScene(QPointF(handleItem->width()/2, handleItem->height()/2)).x();
        if (right <= left || qAbs(centre - (left + right)/2) > 0.75) {
            std::fprintf(stderr, "header gap scene=[%.2f,%.2f] handle centre=%.2f\n", left, right, centre);
            return false;
        }
        return handleItem->isVisible() && handleItem->width() > 0 && handleItem->height() > 0;
    };
    std::function<QQuickItem*(QQuickItem*, const char*)> visual =
        [&](QQuickItem* item, const char* name) -> QQuickItem* {
            if (!item || !item->isVisible()) return nullptr;
            if (item->objectName() == QLatin1String(name)) return item;
            for (auto* child : item->childItems())
                if (auto* found = visual(child, name)) return found;
            return nullptr;
        };
    // A delegate retained by the reuse pool can still be in the visual tree.
    // Inspect the actual visible row, never the first arbitrary descendant.
    auto visibleSize = [&]() -> QQuickItem* {
        auto* viewport = view->findChild<QQuickItem*>("listViewport");
        QQuickItem* row = nullptr;
        if (viewport) QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,0));
        return row ? visual(row, "fileSize") : nullptr;
    };
    auto navigationFrameReady = [&] {
        // Arm only after the caller has observed its new location and populated model.
        // A model's busyChanged signal can run check() before ListView has polished.
        if (barrierStage != stage) {
            barrierStage = stage;
            barrierSerial = frameSerial;
            window->update();
            return false;
        }
        if (frameSerial <= barrierSerial) { window->update(); return false; }
        auto* label = visibleSize();
        if (!label || label->width() <= 0 || label->height() <= 0) {
            window->update();
            return false;
        }
        return true;
    };
    auto rowAligned = [&] {
        auto* label = visibleSize();
        return label && qAbs(label->width() - size->width()) < 0.75
            && qAbs(label->mapToScene(QPointF()).x() - size->mapToScene(QPointF()).x()) < 0.75;
    };
    auto widthIs = [&](int expected) {
        trace("width-assert", expected);
        if (header->property("sizeWidth").toInt() != expected) { trace("header-width-failed", expected, true); return false; }
        QString stored;
        if (!QMetaObject::invokeMethod(model, "columnWidthsJson", Q_RETURN_ARG(QString, stored))) { trace("model-read-failed", expected, true); return false; }
        const auto widths = QJsonDocument::fromJson(stored.toUtf8()).array();
        const bool matches = widths.size() > 1 && widths.at(1).toInt() == expected;
        if (!matches) trace("model-width-failed", expected, true);
        return matches;
    };
    if (stage >= 21 && stage <= 28) {
        auto object = [](QVariant value) -> QObject* {
            if (auto* result = value.value<QObject*>()) return result;
            return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
        };
        auto* loader = view->findChild<QObject*>("activeViewLoader");
        auto* projection = loader ? object(loader->property("item")) : nullptr;
        auto* viewport = projection ? qobject_cast<QQuickItem*>(object(projection->property("viewport"))) : nullptr;
        auto* scrollbar = view->findChild<QQuickItem*>("detailsHorizontalScrollBar");
        auto frameReady = [&] {
            if (barrierStage != stage) { barrierStage = stage; barrierSerial = frameSerial; window->update(); return false; }
            if (frameSerial <= barrierSerial) { window->update(); return false; }
            return true;
        };
        auto liveRow = [&]() -> QQuickItem* {
            QQuickItem* row = nullptr;
            if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0));
            return row && row->property("index").toInt() == 0 && !row->property("entryUri").toString().isEmpty() ? row : nullptr;
        };
        auto aligned = [&] {
            auto* row = liveRow();
            if (!row) return false;
            for (const auto& pair : {qMakePair("rowNameSlot", "headerNameSlot"), qMakePair("fileSize", "headerSizeSlot"), qMakePair("fileModified", "headerModifiedSlot"), qMakePair("fileType", "headerTypeSlot")}) {
                auto* cell = row->findChild<QQuickItem*>(pair.first);
                auto* slot = header->findChild<QQuickItem*>(pair.second);
                if (!cell || !slot || qAbs(cell->width()-slot->width()) > 0.75
                    || qAbs(cell->mapToScene(QPointF()).x()-slot->mapToScene(QPointF()).x()) > 0.75) return false;
            }
            return true;
        };
        auto unchanged = [&] {
            QString widths, selection;
            return QMetaObject::invokeMethod(model, "columnWidthsJson", Q_RETURN_ARG(QString, widths))
                && QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, selection))
                && widths == horizontalWidths && selection == horizontalSelection
                && !view->property("bandActive").toBool();
        };
        if (stage == 28) return;
        if (!frameReady()) return;
        if (stage == 21) {
            if (window->width() != 640 || !root->property("splitOpen").toBool()) return;
            if (!viewport || !scrollbar || !scrollbar->isVisible() || !aligned()) { fail("narrow split lacks aligned live row and horizontal scrollbar"); return; }
            auto* row = liveRow();
            auto* label = row ? row->findChild<QQuickItem*>("cutVisualName") : nullptr;
            auto* slot = row ? row->findChild<QQuickItem*>("rowNameSlot") : nullptr;
            if (!label || !slot || slot->width() < 48 || label->width() <= 0
                || label->property("text").toString().isEmpty()
                || (label->property("measured").toDouble() > label->width() + 1 && !label->property("truncated").toBool())) { fail("narrow split erased the filename"); return; }
            // Establish a nonempty real selection before testing scrollbar admission.
            const auto point = row->mapToScene(QPointF(24, row->height()/2));
            send(QEvent::MouseMove, point, Qt::NoButton);
            send(QEvent::MouseButtonPress, point, Qt::LeftButton);
            send(QEvent::MouseButtonRelease, point, Qt::NoButton);
            stage = 22; return;
        }
        if (stage == 22) {
            if (!liveRow() || !liveRow()->property("isSelected").toBool()
                || !QMetaObject::invokeMethod(model, "columnWidthsJson", Q_RETURN_ARG(QString, horizontalWidths))
                || !QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, horizontalSelection))
                || horizontalSelection == "[]") { fail("horizontal fixture has no selected live row"); return; }
            auto* thumb = qobject_cast<QQuickItem*>(object(scrollbar->property("contentItem")));
            if (!thumb || thumb->width() <= 0 || thumb->width() >= scrollbar->width()) { fail("horizontal thumb has no travel"); return; }
            horizontalStartX = viewport->property("contentX").toDouble();
            horizontalPress = thumb->mapToScene(QPointF(thumb->width()/2, thumb->height()/2));
            horizontalTarget = horizontalPress + QPointF(qMin(60.0, (scrollbar->width()-thumb->width())/2), 0);
            send(QEvent::MouseMove, horizontalPress, Qt::NoButton);
            send(QEvent::MouseButtonPress, horizontalPress, Qt::LeftButton);
            stage = 23; return;
        }
        if (stage == 23) {
            if (!unchanged()) { fail("horizontal scrollbar press changed selection/preferences"); return; }
            send(QEvent::MouseMove, horizontalTarget, Qt::LeftButton);
            stage = 24; return;
        }
        if (stage == 24) {
            if (!viewport || viewport->property("contentX").toDouble() <= horizontalStartX + 1
                || !aligned() || !unchanged()) { fail("real horizontal thumb drag failed scrolling/alignment/selection"); return; }
            send(QEvent::MouseButtonRelease, horizontalTarget, Qt::NoButton);
            stage = 25; return;
        }
        if (stage == 25) {
            if (!unchanged() || !aligned()) { fail("horizontal release changed selection/preferences/alignment"); return; }
            QList<QPointF> corners;
            for (const auto* name : {"folderView", "folderViewSecondary"}) {
                auto* pane = root->findChild<QQuickItem*>(name);
                if (!pane || pane->property("paneFrameRadius").toDouble() <= 3) { fail("split pane corner token missing"); return; }
                corners << pane->mapToScene(QPointF(1, 1)) << pane->mapToScene(QPointF(pane->width()-2, 1));
            }
            QQmlExpression expression(qmlContext(root), root, QStringLiteral("Theme.surface"));
            const auto color = expression.evaluate();
            if (expression.hasError() || !color.canConvert<QColor>()) { fail("canvas color unavailable"); return; }
            const QColor surface = color.value<QColor>();
            const QSize logicalSize(window->width(), window->height());
            m_copyJobGrab = window->contentItem()->grabToImage();
            if (!m_copyJobGrab) { fail("horizontal corner capture unavailable"); return; }
            stage = 28;
            connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, window, corners, surface, logicalSize] {
                const QImage pixels = m_copyJobGrab->image();
                const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".horizontal.png");
                m_copyJobGrab.clear();
                bool clear = saved;
                for (const auto& point : corners) {
                    const QPoint pixel(int(point.x()*pixels.width()/logicalSize.width()), int(point.y()*pixels.height()/logicalSize.height()));
                    clear = clear && pixels.rect().contains(pixel) && pixels.pixelColor(pixel) == surface;
                }
                if (!clear) { std::fprintf(stderr, "header-horizontal: scrolled split corner plate bleed or capture failure\n"); stage = -1; QCoreApplication::exit(882); return; }
                std::fprintf(stderr, "PASS: narrow scrolled split header corner plates preserve rounded canvas corners\n");
                window->resize(originalWindowWidth, window->height());
                stage = 26;
            });
            return;
        }
        if (stage == 26) {
            if (window->width() != originalWindowWidth) return;
            if (!unchanged() || !aligned()) { fail("restoring width changed column preferences/selection/alignment"); return; }
            std::fprintf(stderr, "PASS: narrow split640 retains live filenames; real horizontal scrollbar mouse drag scrolls aligned header/rows without selection or preference mutation; restored window width\n");
            stage = 27; return;
        }
        if (stage == 27) stage = 18;
    }
    if (stage == 0) {
        if (menu->property("visible").toBool()) return;
        if (!click("viewButton")) { fail("View button unavailable"); return; }
        stage = 1; return;
    }
    if (stage == 1) {
        if (!menu->property("opened").toBool()) return;
        if (!click("viewMode-list")) { fail("List menu item unavailable"); return; }
        stage = 2; return;
    }
    if (stage == 2 && qEnvironmentVariableIsSet("HICS_FM_TEST_DETAILS")) {
        if (menu->property("visible").toBool()) return;
        auto* viewport = view->findChild<QQuickItem*>("listViewport");
        if (!viewport) return;
        static bool toggled = false;
        if (!toggled) {
            if (visual(viewport,"detailowner")) { fail("details visible by default"); return; }
            for (const char* action : {"ownerColumnAction","targetColumnAction"}) {
                auto* button = root->findChild<QQuickItem*>(action);
                if (!button || !QMetaObject::invokeMethod(button,"click")) { fail("column action"); return; }
            }
            toggled = true;
            return;
        }
        viewport->setProperty("contentX",viewport->property("contentWidth").toDouble()-viewport->width());
        for (int i=0;i<3;++i) {
            QQuickItem* delegate=nullptr;
            QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,delegate),Q_ARG(int,i));
            auto* target=visual(delegate,"detailtarget");
            auto* owner=visual(delegate,"detailowner");
            if (!target || !owner || !target->property("text").toString().contains("missing-detail-target")) continue;
            const auto name=owner->property("text").toString();
            if (name.isEmpty() || name=="…" || name=="—") return;
            qInfo()<<"PASS lazy owner and dangling link target";
            stage=-1;
            m_copyJobGrab=window->contentItem()->grabToImage();
            if (!m_copyJobGrab) {fail("details capture");return;}
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] {
                const bool saved=m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
                m_copyJobGrab.clear();
                QCoreApplication::exit(saved ? 0 : 881);
            });
            return;
        }
        return;
    }
    if (stage == 2) {
        if (menu->property("visible").toBool()) return;
        if (view->property("mode").toString() != "list" || !geometry()) { fail("initial handle misses column gap"); return; }
        if (!QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, resizeSelection))) {
            fail("cannot snapshot selection"); return;
        }
        monitoringResize = true;
        startWidth = header->property("sizeWidth").toInt();
        pressInHeader = header->mapFromScene(handleItem->mapToScene(QPointF(handleItem->width()/2, handleItem->height()/2)));
        const auto point = header->mapToScene(pressInHeader);
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        stage = 3; return;
    }
    if (stage == 3) {
        if (header->property("sizeWidth").toInt() != startWidth) { fail("press without movement resized"); return; }
        send(QEvent::MouseMove, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -20 : 20, 0)), Qt::LeftButton);
        stage = 4; return;
    }
    if (stage == 4) {
        if (!widthIs(startWidth + 20) || !geometry()) { fail("first drag movement or stored model width differs"); return; }
        send(QEvent::MouseMove, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -40 : 40, 0)), Qt::LeftButton);
        stage = 5; return;
    }
    if (stage == 5) {
        if (!widthIs(startWidth + 40) || !geometry()) { fail("second drag movement differs from fixed-header delta"); return; }
        send(QEvent::MouseMove, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -40 : 40, 0)), Qt::LeftButton);
        stage = 6; return;
    }
    if (stage == 6) {
        if (!widthIs(startWidth + 40)) { fail("stationary held pointer resized"); return; }
        centreBeforeResize = handleItem->mapToScene(QPointF(handleItem->width()/2, 0)).x();
        originalWindowWidth = window->width();
        window->resize(originalWindowWidth + 120, window->height());
        stage = 7; return;
    }
    if (stage == 7) {
        if (window->width() != originalWindowWidth + 120) return;
        if (!widthIs(startWidth + 40) || !geometry()) { fail("window resize moved handle away from gap or changed width"); return; }
        // A minimum-width Details canvas intentionally keeps column coordinates fixed
        // while the viewport grows below that minimum. A flexible canvas must move.
        const bool constrainedCanvas = view->property("detailsContentWidth").isValid()
            && view->property("detailsContentWidth").toDouble() > view->width() + 1;
        if (!constrainedCanvas && qAbs(handleItem->mapToScene(QPointF(handleItem->width()/2, 0)).x() - centreBeforeResize) < 60) {
            fail("window resize fixture did not move the column gap"); return;
        }
        // Controlled stress: resize the window during a held drag, then deliver a
        // stationary pointer event. Moving handle-local coordinates must not add width.
        send(QEvent::MouseMove, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -40 : 40, 0)), Qt::LeftButton);
        stage = 10; return;
    }
    if (stage == 10) {
        if (!widthIs(startWidth + 40)) { fail("stationary pointer after controlled window resize changed width"); return; }
        send(QEvent::MouseButtonRelease, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -40 : 40, 0)), Qt::NoButton);
        monitoringResize = false;
        window->resize(originalWindowWidth, window->height());
        stage = 8; return;
    }
    if (stage == 8) {
        if (window->width() != originalWindowWidth) return;
        if (!geometry()) { fail("restored window left stale handle position"); return; }
        if (!QMetaObject::invokeMethod(model, "autoFitColumn", Q_RETURN_ARG(int, fitted), Q_ARG(int, 1))
            || fitted < 48 || fitted == startWidth + 40) { fail("fixture cannot distinguish auto-fit"); return; }
        const auto point = handleItem->mapToScene(QPointF(handleItem->width()/2, handleItem->height()/2));
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, point, Qt::NoButton, 10);
        // QGuiApplicationPrivate::processMouseEvent delivers second press first,
        // then MouseButtonDblClick at that same timestamp. The press establishes
        // MouseArea's exclusive grab so Qt Quick can deliver the double-click.
        send(QEvent::MouseButtonPress, point, Qt::LeftButton, 20);
        send(QEvent::MouseButtonDblClick, point, Qt::LeftButton, 0);
        send(QEvent::MouseButtonRelease, point, Qt::NoButton, 10);
        stage = 9; return;
    }
    if (stage == 9) {
        if (!navigationFrameReady()) return;
        if (!widthIs(fitted) || !geometry()) { fail("double-click did not apply/store auto-fit"); return; }
        if (!rowAligned()) { fail("auto-fit header/row alignment differs"); return; }
        parentLocation = model->property("location").toString();
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        std::function<QQuickItem*(QQuickItem*)> directoryRow = [&](QQuickItem* item) -> QQuickItem* {
            if (!item || !item->isVisible()) return nullptr;
            if (item->property("isDirectory").toBool() && item->property("entryUri").isValid()) {
                const auto centre = item->mapToItem(viewport, QPointF(item->width()/2, item->height()/2));
                if (QRectF(0, 0, viewport->width(), viewport->height()).contains(centre)) return item;
            }
            for (auto* child : item->childItems()) if (auto* found = directoryRow(child)) return found;
            return nullptr;
        };
        auto* directory = viewport ? directoryRow(viewport) : nullptr;
        if (!directory) { fail("fixture needs a visible nonempty child directory"); return; }
        const auto point = directory->mapToScene(QPointF(directory->width()/2, directory->height()/2));
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, point, Qt::NoButton);
        QKeyEvent press(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier), release(QEvent::KeyRelease, Qt::Key_Return, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        stage = 13; return;
    }
    if (stage == 13) {
        if (model->property("location").toString() == parentLocation || model->property("count").toInt() == 0) return;
        if (!navigationFrameReady()) return;
        childLocation = model->property("location").toString();
        if (!geometry() || !rowAligned()) { fail("child header/row alignment differs"); return; }
        if (!QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, resizeSelection))) {
            fail("cannot snapshot child selection"); return;
        }
        monitoringResize = true;
        childWidth = fitted + 24;
        childDelta = childWidth - header->property("sizeWidth").toInt();
        if (childDelta == 0) { childWidth += 24; childDelta = 24; }
        pressInHeader = header->mapFromScene(handleItem->mapToScene(QPointF(handleItem->width()/2, handleItem->height()/2)));
        const auto point = header->mapToScene(pressInHeader);
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        send(QEvent::MouseMove, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -childDelta : childDelta, 0)), Qt::LeftButton);
        stage = 14; return;
    }
    if (stage == 14) {
        if (!navigationFrameReady()) return;
        if (!widthIs(childWidth) || childWidth == fitted || !geometry() || !rowAligned()) {
            auto* label = visibleSize();
            qWarning() << "child geometry" << label << size << (label ? label->mapToScene(QPointF()) : QPointF()) << size->mapToScene(QPointF());
            fail("child resize must establish distinct, aligned model width"); return;
        }
        send(QEvent::MouseButtonRelease, header->mapToScene(pressInHeader + QPointF(rtlHeader ? -childDelta : childDelta, 0)), Qt::NoButton);
        monitoringResize = false;
        if (!click("backButton")) { fail("Back unavailable"); return; }
        stage = 15; return;
    }
    if (stage == 15) {
        if (model->property("location").toString() != parentLocation || model->property("count").toInt() == 0) return;
        if (!navigationFrameReady()) return;
        if (!widthIs(fitted) || !geometry() || !rowAligned()) { fail("Back did not restore parent model width and header/row alignment"); return; }
        if (!click("forwardButton")) { fail("Forward unavailable"); return; }
        stage = 16; return;
    }
    if (stage == 16) {
        if (model->property("location").toString() != childLocation || model->property("count").toInt() == 0) return;
        if (!navigationFrameReady()) return;
        if (!widthIs(childWidth) || !geometry() || !rowAligned()) { fail("Forward did not restore child width and alignment"); return; }
        if (!click("backButton")) { fail("second Back unavailable"); return; }
        stage = 17; return;
    }
    if (stage == 17) {
        if (model->property("location").toString() != parentLocation || model->property("count").toInt() == 0) return;
        if (!navigationFrameReady()) return;
        if (!widthIs(fitted) || !geometry() || !rowAligned()) { fail("second Back lost parent width/alignment"); return; }
        if (horizontalProbe) {
            originalWindowWidth = window->width();
            if (!root->property("splitOpen").toBool() && !click("splitPanelButton")) { fail("split button unavailable"); return; }
            window->resize(640, window->height());
            stage = 21; return;
        }
        stage = 18;
    }
    if (stage == 18) {
        std::fprintf(stderr, "PASS: reactive header gap; actual two-move drag, stationary pointer, controlled held window resize, double-click estimate auto-fit and per-folder Back/Forward model widths; %d -> %d -> %d; child=%d\n", startWidth, startWidth + 40, fitted, childWidth);
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { QCoreApplication::exit(881); return; }
            stage = 20;
        });
        return;
    }
    return;
}
