// Actual native MenuItems: pointer/keyboard reachability, exclusive state and motion.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_MENU") == 1) {
    static int stage = 0, choice = 0, arrows = 0;
    static bool dispatching = false, intermediate = false, fontStressConfigured = false;
    static bool connected = false, contractChecked = false;
    static quint64 frames = 0, captureBarrier = 0;
    static QString captureSuffix;
    static int captureNext = 0;
    static int inputStage = -1, inputChoice = -1;
    static double pressStartRadius = 0;
    static int originalWidth = 0, zoomBefore = 0;
    static bool hiddenBefore = false;
    static quint64 inputBarrier = 0;
    if (!connected) {
        connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frames; }, Qt::QueuedConnection);
    }
    static QElapsedTimer lifetime, zoomTime;
    if (!lifetime.isValid()) lifetime.start();
    if (lifetime.elapsed() > 20000) {
        std::fprintf(stderr, "view-menu timeout stage=%d choice=%d\n", stage, choice);
        finishSmoke(870); return;
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(16, this, &SmokeProbe::check);
    if (stage == -1) return;
    if (stage == 11) { finishSmoke(0); return; }
    const QStringList modes{"icons", "list", "columns", "gallery", "tree", "list"};
    const QStringList symbols{"grid_view", "view_list", "view_column", "gallery_thumbnail", "account_tree", "view_list"};
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* menu = root->findChild<QObject*>("viewMenu");
    auto* button = root->findChild<QQuickItem*>("viewButton");
    auto* item = root->findChild<QQuickItem*>(("viewMode-" + modes[choice]).toUtf8().constData());
    auto fail = [&](const char* why) {
        std::fprintf(stderr, "view-menu stage %d choice %d: %s\n", stage, choice, why);
        finishSmoke(871);
    };
    if (!view || !menu || !button || !item) { fail("missing actual menu control"); return; }
    if (!contractChecked) {
        const QPair<QObject*, const char*> contracts[] = {
            {view, "mode"}, {view, "switching"}, {view, "zoomLevel"},
            {button, "text"}, {button, "trailingSymbol"}, {menu, "count"},
            {menu, "opened"}, {model, "showHidden"}};
        for (const auto& contract : contracts) {
            if (!contract.first->property(contract.second).isValid()) { fail("missing reflected menu API"); return; }
        }
        QAccessible::setActive(true);
        contractChecked = true;
    }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()) return;
    auto mouse = [&](QQuickItem* target, QEvent::Type type, Qt::MouseButtons buttons) {
        if (!target->window() || !target->isVisible() || !target->isEnabled()) return false;
        QRectF visible = target->mapRectToScene(target->boundingRect()).intersected(
            QRectF(0, 0, target->window()->width(), target->window()->height()));
        for (auto* ancestor = target->parentItem(); ancestor; ancestor = ancestor->parentItem()) {
            if (!ancestor->isVisible() || ancestor->opacity() <= 0) return false;
            if (ancestor->clip()) visible = visible.intersected(ancestor->mapRectToScene(ancestor->boundingRect()));
        }
        if (visible.width() < 2 || visible.height() < 2) return false;
        const auto point = visible.center();
        QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton, buttons, Qt::NoModifier);
        static ulong stamp = 120000;
        if (type == QEvent::MouseMove) stamp += 1000;
        event.setTimestamp(stamp++);
        QCoreApplication::sendEvent(target->window(), &event);
        return true;
    };
    auto click = [&](QQuickItem* target) {
        return mouse(target, QEvent::MouseMove, Qt::NoButton)
            && mouse(target, QEvent::MouseButtonPress, Qt::LeftButton)
            && mouse(target, QEvent::MouseButtonRelease, Qt::NoButton);
    };
    auto key = [&](int code) {
        QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier), release(QEvent::KeyRelease, code, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto frame = [&](const QString& suffix, int next) {
        captureSuffix = suffix;
        captureNext = next;
        captureBarrier = frames;
        stage = -2;
        window->update();
    };
    auto inputFrameReady = [&] {
        if (inputStage != stage || inputChoice != choice) {
            inputStage = stage; inputChoice = choice; inputBarrier = frames; window->update(); return false;
        }
        if (frames <= inputBarrier) { window->update(); return false; }
        return true;
    };
    if (stage == -2) {
        if (frames <= captureBarrier) { window->update(); return; }
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + captureSuffix);
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(872); return; }
            stage = captureNext;
        });
        return;
    }
    if (stage == 0) {
        if (!originalWidth) {
            originalWidth = window->width();
            const QStringList submenus{"archiveEncodingMenu", "sizeUnitsMenu", "viewOptionsMenu"};
            if (menu->property("count").toInt() != 5 + submenus.size()) {
                fail("expected five modes and three submenus"); return;
            }
            for (int i = 0; i < submenus.size(); ++i) {
                QQuickItem* entry = nullptr;
                if (!QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, entry),
                                               Q_ARG(int, 5 + i)) || !entry) {
                    fail("missing native submenu entry"); return;
                }
                auto* child = entry->property("subMenu").value<QObject*>();
                if (!child || child->objectName() != submenus[i]) {
                    fail("wrong submenu order"); return;
                }
            }
            stage = 30; return;
        }
        if (!fontStressConfigured && qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_LARGE_TEXT") == 1) {
            fontStressConfigured = true;
            for (int index = 0; index < menu->property("count").toInt(); ++index) {
                QQuickItem* row = nullptr;
                if (!QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index))) { fail("cannot inspect menu text"); return; }
                // Separators are Controls too, but are not text-bearing entries.
                if (!row || !row->property("text").isValid() || !row->property("font").isValid()) continue;
                QFont font = row->property("font").value<QFont>();
                if (font.pixelSize() > 0) font.setPixelSize(font.pixelSize() * 2);
                else if (font.pointSizeF() > 0) font.setPointSizeF(font.pointSizeF() * 2);
                else { fail("menu font has no resolved size"); return; }
                row->setProperty("font", font);
            }
            // Controlled component-level 200% text stress, not a claim that the
            // product already exposes a global text-scale setting.
            return;
        }
        // Escape starts an exit transition; a press while it is still visible is
        // outside-dismiss input, not a fresh click on the underlying toolbar.
        if (menu->property("visible").toBool() || !inputFrameReady()) return;
        QAccessible::setActive(true);
        if (!click(button)) { fail("View button not clickable"); return; }
        arrows = 0;
        stage = 1; return;
    }
    if (stage == 1) {
        if (!menu->property("opened").toBool() || !inputFrameReady()) return;
        if (choice == 5) { stage = 10; return; }
        if (!click(item)) { fail("mode item not clickable"); return; }
        stage = 2; return;
    }
    if (stage == 10) {
        if (item->property("activeFocus").toBool()) { stage = 2; key(Qt::Key_Space); return; }
        if (++arrows > menu->property("count").toInt() + 2) { fail("keyboard cannot reach mode"); return; }
        key(Qt::Key_Down); return;
    }
    if (stage == 2) {
        if (menu->property("visible").toBool() || !inputFrameReady()) return;
        if (view->property("switching").toBool()) return;
        if (!view->hasActiveFocus()) { fail("ordinary menu choice did not restore content focus"); return; }
        if (view->property("mode").toString() != modes[choice] || button->property("symbol").toString() != symbols[choice]
            || button->property("text").toString() != item->property("text").toString()
            || button->property("trailingSymbol").toString() != QStringLiteral("expand_more")) {
            fail("activation/toolbar glyph differs from chosen mode"); return;
        }
        if (!click(button)) { fail("cannot reopen menu"); return; }
        stage = 3; return;
    }
    if (stage == 3) {
        if (!menu->property("opened").toBool()
            || qAbs(menu->property("opacity").toDouble() - 1) > 0.001
            || qAbs(menu->property("scale").toDouble() - 1) > 0.001) return;
        auto* menuContent = menu->property("contentItem").value<QQuickItem*>();
        if (menu->property("parent").value<QQuickItem*>() != button || !menuContent) {
            fail("view popup is not anchored to its actual toolbar button"); return;
        }
        const auto contentRect = menuContent->mapRectToScene(menuContent->boundingRect());
        const auto buttonRect = button->mapRectToScene(button->boundingRect());
        const QRectF windowRect(0, 0, window->width(), window->height());
        if (!windowRect.adjusted(-1, -1, 1, 1).contains(contentRect)
            || contentRect.right() < buttonRect.left() || contentRect.left() > buttonRect.right()) {
            fail("view popup content is detached from button or outside window"); return;
        }
        // When it fits below the anchor, a toolbar menu must not become a
        // pointer-positioned context menu. Oversized text may require Qt's clamp.
        if (menu->property("height").toDouble() + buttonRect.bottom() + 16 < window->height()
            && contentRect.top() < buttonRect.bottom() - 1) {
            fail("view popup did not open below its toolbar anchor"); return;
        }
        int checked = 0;
        for (int index = 0; index < 5; ++index) {
            auto* candidate = root->findChild<QQuickItem*>(("viewMode-" + modes[index]).toUtf8().constData());
            if (!candidate || candidate->property("indicator").value<QObject*>() != nullptr) { fail("native checkbox indicator remains"); return; }
            if (candidate->property("firstChoice").toBool() != (index == 0)
                || candidate->property("lastChoice").toBool() != (index == 4)) {
                fail("view choice group boundaries differ from actual rows"); return;
            }
            const bool selected = candidate->property("checked").toBool();
            checked += selected;
            auto* accessible = QAccessible::queryAccessibleInterface(candidate);
            if (!accessible || accessible->role() != QAccessible::RadioButton || accessible->state().checked != selected) {
                fail("single-choice accessibility differs from visual state"); return;
            }
        }
        if (checked != 1 || !item->property("checked").toBool()) { fail("mode choices are not exclusive"); return; }
        frame(".menu-" + modes[choice] + ".png", choice == 0 ? 24 : 8);
        return;
    }
    if (stage == 24) {
        if (!mouse(item, QEvent::MouseMove, Qt::NoButton)) { fail("selected hover unavailable"); return; }
        stage = 25; return;
    }
    if (stage == 25) {
        if (!item->property("hovered").toBool() || !item->hasActiveFocus() || !inputFrameReady()) return;
        frame(".menu-selected-focus-hover.png", 12); return;
    }
    if (stage == 12) {
        auto* other = root->findChild<QQuickItem*>("viewMode-list");
        if (!other || other->property("checked").toBool() || !mouse(other, QEvent::MouseMove, Qt::NoButton)) {
            fail("unselected hover target unavailable"); return;
        }
        stage = 13; return;
    }
    if (stage == 13) {
        auto* other = root->findChild<QQuickItem*>("viewMode-list");
        auto* layer = other ? other->findChild<QQuickItem*>("menuItemStateLayer") : nullptr;
        if (!other || !layer) { fail("missing actual hover state layer"); return; }
        if (!other->property("hovered").toBool() || qAbs(layer->opacity() - 0.08) > 0.001) return;
        frame(".menu-hover.png", 14); return;
    }
    if (stage == 14) {
        auto* other = root->findChild<QQuickItem*>("viewMode-list");
        if (!other) { fail("missing keyboard target"); return; }
        std::fprintf(stderr, "view-menu focus arrow=%d current=%d targetFocus=%d targetActive=%d menuFocus=%d active=%s\n",
            arrows, menu->property("currentIndex").toInt(), static_cast<int>(other->hasFocus()),
            static_cast<int>(other->hasActiveFocus()), menu->property("activeFocus").toBool(),
            window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "none");
        // Hover already focused List. Move up, then down back to it: native Qt
        // Menu navigation does not wrap at the last row.
        if (arrows == 0) {
            key(Qt::Key_End);
            if (menu->property("currentIndex").toInt()!=menu->property("count").toInt()-1) {fail("End");return;}
            key(Qt::Key_Home);
            if (menu->property("currentIndex").toInt()!=0) {fail("Home");return;}
            const auto query = other->property("searchKeywords").toString();
            if(query.isEmpty()){fail("no search keyword");return;}
            QKeyEvent search(QEvent::KeyPress,Qt::Key_unknown,Qt::NoModifier,query);
            QCoreApplication::sendEvent(window,&search);
            if (menu->property("currentIndex").toInt()!=1 || menu->property("searchText").toString()!=query) {fail("keyword search");return;}
            arrows = -1;
            frame(".view-search.png", 14); return;
        }
        if (arrows == -1) {
            const auto query = other->property("searchKeywords").toString();
            if (!other->hasActiveFocus() || !other->isVisible() || item->isVisible()) { fail("filtered actions or focus"); return; }
            key(Qt::Key_Backspace);
            if (menu->property("searchText").toString()!=query.chopped(1)) {fail("search edit");return;}
            key(Qt::Key_Escape);
            if (!menu->property("opened").toBool() || !menu->property("searchText").toString().isEmpty()) {fail("Escape dismissed two levels");return;}
            arrows = 1; key(Qt::Key_Home); return;
        }
        if (other->hasActiveFocus()) {
            if (other->property("checked").toBool()) { fail("focus changed selection"); return; }
            frame(".menu-focus.png", 4); return;
        }
        if (++arrows > menu->property("count").toInt() + 2) { fail("keyboard focus unreachable"); return; }
        key(Qt::Key_Down); return;
    }
    if (stage == 4) {
        item = root->findChild<QQuickItem*>("viewMode-list");
        auto* background = item ? qobject_cast<QQuickItem*>(item->property("background").value<QObject*>()) : nullptr;
        if (!background) { fail("missing alternative press shape"); return; }
        pressStartRadius = background->property("radius").toDouble();
        if (!mouse(item, QEvent::MouseMove, Qt::NoButton) || !mouse(item, QEvent::MouseButtonPress, Qt::LeftButton) || !item->property("down").toBool()) { fail("press not delivered immediately"); return; }
        stage = 5; return;
    }
    if (stage == 5) {
        item = root->findChild<QQuickItem*>("viewMode-list");
        auto* background = qobject_cast<QQuickItem*>(item->property("background").value<QObject*>());
        if (!background || !item->property("down").toBool()) { fail("lost held press"); return; }
        const double radius = background->property("radius").toDouble();
        // The pressed alternative is unselected: sample its real starting shape
        // rather than assuming the selected row's radiusMedium.
        QQmlExpression small(qmlContext(item), item, QStringLiteral("Theme.radiusSmall"));
        const double target = small.evaluate().toDouble();
        if (small.hasError() || qAbs(pressStartRadius - target) < 0.01) { fail("cannot distinguish press shape tokens"); return; }
        if (radius > qMin(target, pressStartRadius) + 0.01 && radius < qMax(target, pressStartRadius) - 0.01) intermediate = true;
        if (qAbs(radius - target) > 0.01) return;
        const bool reduced = m_engine.rootContext()->contextProperty("hicsReducedMotion").toBool();
        if (!reduced && !intermediate) { fail("normal press shape skipped every intermediate state"); return; }
        if (item->property("checked").toBool()) { fail("pressed alternative already selected before release"); return; }
        frame(".menu-pressed.png", 6); return;
    }
    if (stage == 6) {
        item = root->findChild<QQuickItem*>("viewMode-list");
        if (!mouse(item, QEvent::MouseButtonRelease, Qt::NoButton)) { fail("release not delivered"); return; }
        stage = 7; return;
    }
    if (stage == 7) {
        if (menu->property("visible").toBool()) return;
        if (view->property("mode").toString() != QStringLiteral("list")) { fail("held alternative press did not select List"); return; }
        stage = 8;
    }
    if (stage == 8) {
        key(Qt::Key_Escape);
        if (choice + 1 < static_cast<int>(modes.size())) { ++choice; stage = 0; return; }
        stage = 20; return;
    }
    // Closed control and submenu use real pointer/key delivery, never invoke triggered().
    if (stage >= 30 && stage <= 47) {
        auto* options = root->findChild<QObject*>("viewOptionsMenu");
        auto* entry = root->findChild<QQuickItem*>("viewOptionsAction");
        auto* zoom = root->findChild<QQuickItem*>("zoomInAction");
        auto* hidden = root->findChild<QQuickItem*>("showHiddenAction");
        if (!options || !entry || !zoom || !hidden) { fail("missing native options controls"); return; }
        if (!options->property("opened").isValid() || !options->property("visible").isValid()
            || !hidden->property("checked").isValid()) { fail("missing reflected submenu API"); return; }
        if (stage == 30 || stage == 32) {
            QQuickItem* selected = nullptr;
            for (int n = 0; n < 5; ++n) {
                auto* row = root->findChild<QQuickItem*>(("viewMode-" + modes[n]).toUtf8().constData());
                if (row && row->property("checked").toBool()) selected = row;
            }
            if (!selected || button->property("text").toString() != selected->property("text").toString()
                || button->property("trailingSymbol").toString() != QStringLiteral("expand_more")) {
                fail("closed control lost current mode label or chevron"); return;
            }
            auto* accessible = QAccessible::queryAccessibleInterface(button);
            if (!accessible || !accessible->text(QAccessible::Name).contains(selected->property("text").toString())) {
                fail("closed control accessible name lost mode"); return;
            }
            if (!inputFrameReady()) return;
            frame(stage == 30 ? ".view-button.png" : ".view-button-narrow.png", stage + 1); return;
        }
        if (stage == 31) { window->setWidth(640); stage = 32; return; }
        if (stage == 33) { window->setWidth(originalWidth); stage = 34; return; }
        if (stage == 34) {
            if (!inputFrameReady()) return;
            if (!click(button)) { fail("cannot open options parent"); return; }
            stage = 35; return;
        }
        if (stage == 35) {
            if (!menu->property("opened").toBool() || !inputFrameReady()) return;
            if (!click(entry)) { fail("native submenu entry not mouse reachable"); return; }
            stage = 36; return;
        }
        if (stage == 36) {
            if (!options->property("opened").toBool() || !inputFrameReady()) return;
            frame(".view-options.png", 37); return;
        }
        if (stage == 37) { key(Qt::Key_Left); stage = 38; return; }
        if (stage == 38) {
            if (options->property("visible").toBool()) return;
            if (!menu->property("opened").toBool()) { fail("Left dismissed parent instead of submenu"); return; }
            if (!entry->hasActiveFocus()) { fail("Left did not return focus to submenu entry"); return; }
            key(Qt::Key_Right); stage = 39; return;
        }
        if (stage == 39) {
            if (!options->property("opened").toBool() || !inputFrameReady()) return;
            key(Qt::Key_Escape); stage = 40; return;
        }
        if (stage == 40) {
            if (options->property("visible").toBool()) return;
            if (!menu->property("opened").toBool()) { fail("Escape did not preserve parent cascade"); return; }
            key(Qt::Key_Right); stage = 41; return;
        }
        if (stage == 41) {
            if (!options->property("opened").toBool() || !inputFrameReady()) return;
            zoomBefore = view->property("zoomLevel").toInt();
            if (!zoom->isEnabled() || !click(zoom)) { fail("zoom command inaccessible"); return; }
            zoomTime.start();
            stage = 42; return;
        }
        if (stage == 42) {
            if (options->property("visible").toBool() || menu->property("visible").toBool() || !inputFrameReady()) return;
            if (view->property("zoomLevel").toInt() != zoomBefore + 1) { fail("actual zoom command had no effect"); return; }
            auto* notice = view->findChild<QQuickItem*>("zoomIndicator");
            if (!notice || (zoomTime.elapsed() < 900 && !notice->isVisible())) {
                fail("zoom notice absent or too brief"); return;
            }
            if (notice->isVisible()) {
                if (zoomTime.elapsed() > 2100) fail("zoom notice stayed visible");
                return;
            }
            if (!click(button)) { fail("menu unavailable after zoom"); return; }
            stage = 43; return;
        }
        if (stage == 43) {
            if (!menu->property("opened").toBool() || !inputFrameReady()) return;
            if (!click(entry)) { fail("options unavailable after zoom"); return; }
            stage = 44; return;
        }
        if (stage == 44) {
            if (!options->property("opened").toBool() || !inputFrameReady()) return;
            hiddenBefore = model->property("showHidden").toBool();
            if (!click(hidden)) { fail("hidden command inaccessible"); return; }
            stage = 45; return;
        }
        if (stage == 45) {
            if (model->property("busy").toBool() || menu->property("visible").toBool() || options->property("visible").toBool() || !inputFrameReady()) return;
            if (model->property("showHidden").toBool() == hiddenBefore
                || hidden->property("checked").toBool() != model->property("showHidden").toBool()) {
                fail("actual hidden command had no effect or lost its check state"); return;
            }
            if (!click(button)) { fail("menu unavailable after hidden command"); return; }
            stage = 46; return;
        }
        if (stage == 46) {
            if (!menu->property("opened").toBool() || !inputFrameReady()) return;
            key(Qt::Key_Escape); stage = 47; return;
        }
        if (stage == 47) {
            if (menu->property("visible").toBool()) return;
            std::fprintf(stderr, "PASS: labelled closed View control normal/narrow, native mouse/Right/Left/Escape submenu, actual zoom and hidden commands\n");
            stage = 0; return;
        }
    }
    if (stage == 20) {
        if (menu->property("visible").toBool() || view->property("switching").toBool()) return;
        captureBarrier = frames; stage = 21; window->update(); return;
    }
    if (stage == 21) {
        if (frames <= captureBarrier) { window->update(); return; }
        // Controlled scheduling injection, separate from the pointer/key route:
        // a mode handoff queues its cleanup before a new popup takes ownership.
        if (!QMetaObject::invokeMethod(view, "focusContent") || !view->hasActiveFocus()) {
            fail("controlled focus baseline unavailable"); return;
        }
        stage = 22; captureBarrier = frames;
        if (!QMetaObject::invokeMethod(view, "setMode", Q_ARG(QVariant, QVariant(QStringLiteral("tree"))))
            || !QMetaObject::invokeMethod(menu, "open")) { fail("controlled mode/popup scheduling unavailable"); return; }
        window->update(); return;
    }
    if (stage == 22) {
        if (view->property("switching").toBool() || !menu->property("opened").toBool()
            || frames <= captureBarrier) { window->update(); return; }
        if (view->hasActiveFocus() || !menu->property("activeFocus").toBool()) {
            std::fprintf(stderr, "view-menu queued handoff viewFocus=%d menuFocus=%d active=%s\n",
                static_cast<int>(view->hasActiveFocus()), menu->property("activeFocus").toBool(),
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "none");
            fail("queued mode handoff stole newer popup focus"); return;
        }
        stage = 23; key(Qt::Key_Escape); return;
    }
    if (stage == 23) {
        if (menu->property("visible").toBool()) return;
        std::fprintf(stderr, "PASS: five native HICS view choices, exclusive radio semantics, pointer/key activation, ordinary content focus, glyphs and unselected press motion\n");
        std::fprintf(stderr, "PASS: controlled queued mode handoff preserves newer popup focus and Escape\n");
        stage = 9;
        frame(QString(), 11); return;
    }
    return;
}
