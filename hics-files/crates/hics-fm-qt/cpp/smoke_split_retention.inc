// VIS-070 / VIS-069: real-root input, stable pane identity. Include BEFORE generic
// readiness returns. No filesystem jobs are started; this is not a job-race test.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_RETENTION") == 1) {
    struct SplitRetentionProbe {
        int stage = 0, frameStage = -1, reportedStage = -1;
        bool connected = false, dispatching = false;
        quint64 frames = 0, barrier = 0;
        ulong stamp = 1300000;
        QElapsedTimer deadline;
        QPointer<QObject> primary, secondary, kept, hidden, projection, directory;
        QString location, mode, lead, filter, hiddenLocation;
        int cursor = -1, selected = 0, columns = 0, hiddenCursor = -1, hiddenSelected = 0;
        qreal offset = 0;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static SplitRetentionProbe p;
    if (!p.deadline.isValid()) { p.deadline.start(); QAccessible::setActive(true); }
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frames; }, Qt::QueuedConnection);
    }
    QTimer::singleShot(20, this, &SmokeProbe::check);
    if (p.dispatching) return;
    QScopedValueRollback<bool> dispatchGuard(p.dispatching, true);
    auto fail = [&](const char* why) {
        qWarning() << "split-retention stage" << p.stage << why << "elapsed" << p.deadline.elapsed()
                   << "split" << root->property("splitOpen") << "secondary" << root->property("secondaryActive")
                   << "focus" << window->activeFocusItem();
        p.stage = -1; QCoreApplication::exit(899);
    };
    if (p.stage < 0) return;
    if (p.deadline.elapsed() > 35000) { fail("own readiness deadline"); return; }
    auto object = [](QObject* owner, const char* name) -> QObject* {
        return owner ? owner->findChild<QObject*>(QString::fromLatin1(name)) : nullptr;
    };
    auto ref = [](QObject* owner, const char* name) -> QObject* {
        if (!owner) return nullptr;
        const QVariant v = owner->property(name);
        if (auto* result = v.value<QObject*>()) return result;
        return v.canConvert<QJSValue>() ? v.value<QJSValue>().toQObject() : nullptr;
    };
    auto prop = [&](QObject* owner, const char* name) -> QVariant {
        const QVariant v = owner ? owner->property(name) : QVariant();
        if (!v.isValid()) fail("missing reflected property");
        return v;
    };
    auto frame = [&] {
        if (p.frameStage != p.stage) { p.frameStage = p.stage; p.barrier = p.frames; window->update(); return false; }
        if (p.frames <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers mods = Qt::NoModifier, QString text = {}) {
        QKeyEvent down(QEvent::KeyPress, code, mods, text), up(QEvent::KeyRelease, code, mods, text);
        QCoreApplication::sendEvent(window, &down); QCoreApplication::sendEvent(window, &up);
    };
    auto type = [&](const QString& text) { for (const auto ch : text) key(ch.toUpper().unicode(), Qt::NoModifier, QString(ch)); };
    auto clippedRect = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return QRectF();
        QRectF r = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* a = item->parentItem(); a; a = a->parentItem())
            if (a->clip()) r = r.intersected(a->mapRectToScene(a->boundingRect()));
        return r;
    };
    auto click = [&](QObject* target) {
        const auto r = clippedRect(qobject_cast<QQuickItem*>(target));
        if (r.isEmpty()) return false;
        const auto point = r.center();
        for (auto event : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent e(event, point, point, event == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                event == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
            e.setTimestamp(++p.stamp); QCoreApplication::sendEvent(window, &e);
        }
        return true;
    };
    auto navigate = [&](const QString& path) {
        key(Qt::Key_L, Qt::ControlModifier); key(Qt::Key_A, Qt::ControlModifier); type(path); key(Qt::Key_Return);
    };
    auto atPath = [&](QObject* view, const QString& path) {
        const auto location = prop(view, "activeLocation").toString();
        return location == path || location == QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded);
    };
    auto ready = [&](QObject* view) {
        auto* d = ref(view, "activeDirectoryModel");
        return d && !prop(d, "busy").toBool() && !prop(d, "sorting").toBool() && !prop(d, "refreshing").toBool();
    };
    auto projection = [&](QObject* view) { return ref(object(view, "activeViewLoader"), "item"); };
    auto viewport = [&](QObject* view) -> QObject* {
        auto* projected = projection(view);
        if (prop(view, "mode").toString() != "columns") return ref(projected, "viewport");
        auto* columnsViewport = object(projected, "columnsViewport");
        QQuickItem* card = nullptr;
        if (!columnsViewport || !QMetaObject::invokeMethod(columnsViewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, card),
                Q_ARG(int, prop(projected, "activeColumn").toInt()))) return nullptr;
        // Only inspect the live card returned by itemAtIndex, never pooled rows/cards.
        return card ? card->findChild<QObject*>(QStringLiteral("columnsList-%1").arg(prop(projected, "activeColumn").toInt())) : nullptr;
    };
    auto visibleSelection = [&](QObject* view) {
        auto* vp = viewport(view);
        QQuickItem* delegate = nullptr;
        const int index = prop(view, "currentIndex").toInt();
        if (!vp || index < 0 || !QMetaObject::invokeMethod(vp, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, delegate), Q_ARG(int, index))) return false;
        if (delegate && clippedRect(delegate).isEmpty()) {
            static int reportedVisibilityStage = -1;
            if (reportedVisibilityStage != p.stage) {
                reportedVisibilityStage = p.stage;
                qWarning() << "split selected delegate clipped" << p.stage << index << delegate
                           << "scene" << delegate->mapRectToScene(delegate->boundingRect())
                           << "contentY" << prop(vp, "contentY");
                for (auto* a = delegate->parentItem(); a; a = a->parentItem())
                    if (a->clip()) qWarning() << "clip ancestor" << a << a->mapRectToScene(a->boundingRect());
            }
            return false;
        }
        if (!delegate || prop(delegate, "index").toInt() != index || !prop(delegate, "isSelected").toBool()) return false;
        QString uri;
        auto* directory = ref(view, "activeDirectoryModel");
        if (!directory || !QMetaObject::invokeMethod(directory, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, index))) return false;
        return prop(delegate, "entryUri").toString() == uri;
    };
    auto filterState = [&](QObject* directory) {
        QString result;
        if (!directory || !QMetaObject::invokeMethod(directory, "filterStateJson", Q_RETURN_ARG(QString, result))) fail("filterStateJson QString invocation");
        return result;
    };
    // Native Qt backend only: walk the published window tree, not a direct query
    // of a cached/ignored pane. This does not exercise AT-SPI D-Bus or Orca.
    auto accessibleTree = [&](bool both, bool requireFocus) {
        auto* kept = qobject_cast<QQuickItem*>(p.kept.data());
        auto* hidden = qobject_cast<QQuickItem*>(p.hidden.data());
        auto* top = QAccessible::queryAccessibleInterface(window);
        struct Node { QAccessibleInterface* iface; int depth; };
        QVector<Node> pending;
        if (top) pending.append({top, 0});
        QSet<QAccessible::Id> seen;
        int nodes[2] = {}, hosts[2] = {}, focusable[2] = {}, focused[2] = {};
        int unsafeHidden = 0;
        QStringList diagnostic;
        auto paneOf = [&](QAccessibleInterface* iface) {
            auto* item = iface ? qobject_cast<QQuickItem*>(iface->object()) : nullptr;
            if (item && kept && (item == kept || kept->isAncestorOf(item))) return 0;
            if (item && hidden && (item == hidden || hidden->isAncestorOf(item))) return 1;
            return -1;
        };
        bool bounded = true;
        while (!pending.isEmpty()) {
            const auto node = pending.takeLast();
            auto* iface = node.iface;
            if (!iface || !iface->isValid()) { bounded = false; break; }
            const auto id = QAccessible::uniqueId(iface);
            if (seen.contains(id)) { bounded = false; break; }
            seen.insert(id);
            if (seen.size() > 8192 || node.depth > 128) { bounded = false; break; }
            const int pane = paneOf(iface);
            const auto state = iface->state();
            if (pane >= 0) {
                ++nodes[pane];
                // Qt 6.12 enumerates invisible children and flattens ignored
                // containers. Inspect every hidden node's native state instead
                // of confusing cached reachability with visible AT exposure.
                if (pane == 1 && (!state.invisible || !state.disabled || state.focusable || state.focused)) ++unsafeHidden;
                if (!state.invisible && !state.disabled) {
                    focusable[pane] += state.focusable;
                    focused[pane] += state.focused;
                    if ((iface->role() == QAccessible::List || iface->role() == QAccessible::Table)
                        && iface->text(QAccessible::Name) == (pane == 0 ? kept : hidden)->property("accessibilityName").toString()) ++hosts[pane];
                }
                if (diagnostic.size() < 80)
                    diagnostic.append(QStringLiteral("pane=%1 role=%2 object=%3 class=%4 name=%5 invisible=%6 disabled=%7 focusable=%8 focused=%9")
                        .arg(pane).arg(int(iface->role()))
                        .arg(iface->object() ? iface->object()->objectName() : QStringLiteral("<virtual>"))
                        .arg(iface->object() ? QString::fromLatin1(iface->object()->metaObject()->className()) : QStringLiteral("<virtual>"))
                        .arg(iface->text(QAccessible::Name)).arg(state.invisible).arg(state.disabled).arg(state.focusable).arg(state.focused));
            }
            const int count = iface->childCount();
            if (count < 0 || count > 8192 || pending.size() + count > 8192) { bounded = false; break; }
            for (int i = 0; i < count; ++i) pending.append({iface->child(i), node.depth + 1});
        }
        const int focusPane = top ? paneOf(top->focusChild()) : -1;
        const bool valid = bounded && top && hosts[0] > 0 && focusable[0] > 0
            && (both ? hosts[1] > 0 && focusable[1] > 0 : unsafeHidden == 0 && hosts[1] == 0)
            && (!requireFocus || focused[0] > 0) && (both || focusPane != 1);
        if (!valid) {
            qWarning() << "split native QAccessible mismatch stage" << p.stage << "bounded" << bounded
                       << "visited" << seen.size() << "both" << both << "requireFocus" << requireFocus
                       << "kept nodes/hosts/focusable/focused" << nodes[0] << hosts[0] << focusable[0] << focused[0]
                       << "other nodes/hosts/focusable/focused" << nodes[1] << hosts[1] << focusable[1] << focused[1]
                       << "window focusChild pane" << focusPane;
            qWarning() << "unsafe hidden native states" << unsafeHidden;
            for (const auto& line : diagnostic) qWarning().noquote() << line;
            fail("native QAccessible reachable-tree contract");
        }
        return valid;
    };
    const bool primaryVariant = qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_RETENTION_PRIMARY") == 1;
    const bool columnsVariant = qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_RETENTION_COLUMNS") == 1;
    const QString home = QDir::homePath();
    auto* primary = object(root, "folderView");
    auto* secondary = ref(ref(object(root, "secondaryPanelLoader"), "item"), "fileView");
    auto* active = ref(root, "activeFileView");
    auto* bar = object(root, "filterBar");
    auto* needle = object(bar, "filterNeedle");
    if (p.stage != p.reportedStage) {
        p.reportedStage = p.stage;
        qWarning() << "split-retention entered" << p.stage << "location" << (active ? active->property("activeLocation") : QVariant())
                   << "mode" << (active ? active->property("mode") : QVariant())
                   << "address" << (object(root, "addressField") ? object(root, "addressField")->property("text") : QVariant())
                   << "focus" << window->activeFocusItem();
    }
    if (!primary || !ready(primary) || !root->property("fontsReady").toBool()) return;
    if (p.stage == 0) {
        if (!home.startsWith("/var/tmp/dpfm/") || !QFile::exists(home + "/../split-retention-fixture")) { fail("private fixture required"); return; }
        p.primary = primary; p.stage = 1; navigate(home + "/primary-a"); return;
    }
    if (p.stage == 1) {
        if (!atPath(primary, home + "/primary-a") || !frame()) return;
        p.stage = 2; navigate(home + "/primary-b"); return;
    }
    if (p.stage == 2) {
        if (!atPath(primary, home + "/primary-b") || !frame()) return;
        p.stage = 3; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
    }
    if (!secondary || !ready(secondary)) return;
    if (p.stage == 3) {
        if (!prop(root, "splitOpen").toBool() || active != secondary || !frame()) return;
        p.secondary = secondary; p.stage = 4; navigate(home + "/secondary-a"); return;
    }
    if (p.stage == 4) {
        if (!atPath(secondary, home + "/secondary-a") || !frame()) return;
        p.stage = 5; navigate(home + "/secondary-b"); return;
    }
    if (p.stage == 5) {
        if (!atPath(secondary, home + "/secondary-b") || !frame()) return;
        p.stage = 6;
        if (primaryVariant && !click(object(primary, "viewBackground"))) fail("primary physical activation unavailable");
        return;
    }
    if (p.stage == 6) {
        if (active != (primaryVariant ? primary : secondary) || !frame()) return;
        p.kept = active; p.hidden = primaryVariant ? secondary : primary;
        if (columnsVariant) {
            p.stage = 7; if (!click(object(root, "viewButton"))) fail("mode toolbar unavailable");
        } else p.stage = 9;
        return;
    }
    if (p.stage == 7) {
        auto* menu = object(root, "viewMenu");
        if (!menu || !prop(menu, "opened").toBool() || !frame()) return;
        p.stage = 8; if (!click(object(menu, "viewMode-columns"))) fail("columns action unavailable"); return;
    }
    if (p.stage == 8) {
        auto* menu = object(root, "viewMenu");
        if (prop(active, "mode").toString() != "columns" || !ready(active)
            || prop(active, "switching").toBool() || prop(menu, "chainOpen").toBool() || !frame()) return;
        p.stage = 80; key(Qt::Key_L, Qt::ControlModifier); return;
    }
    if (p.stage == 80) {
        auto* address = object(root, "addressField");
        if (!address || !prop(address, "activeFocus").toBool() || !frame()) return;
        p.stage = 81;
        key(Qt::Key_A, Qt::ControlModifier);
        type(home + (primaryVariant ? "/primary-a" : "/secondary-a"));
        key(Qt::Key_Return); return;
    }
    if (p.stage == 81) {
        if (!atPath(active, home + (primaryVariant ? "/primary-a" : "/secondary-a")) || !frame()) return;
        p.stage = 82; navigate(home + (primaryVariant ? "/primary-b" : "/secondary-b")); return;
    }
    if (p.stage == 82) {
        if (!atPath(active, home + (primaryVariant ? "/primary-b" : "/secondary-b")) || !frame()) return;
        p.stage = 9; return;
    }
    if (p.stage == 9) { if (!frame()) return; p.stage = 10; key(Qt::Key_Left, Qt::AltModifier); return; }
    const QString prefix = primaryVariant ? "/primary-" : "/secondary-";
    if (p.stage == 10) {
        if (!atPath(active, home + prefix + "a") || !frame()) return;
        p.stage = 11; key(Qt::Key_Right, Qt::AltModifier); return;
    }
    if (p.stage == 11) {
        if (!atPath(active, home + prefix + "b") || !frame()) return;
        p.stage = 12; key(Qt::Key_PageDown); key(Qt::Key_PageDown); return;
    }
    if (p.stage == 12) {
        auto* vp = viewport(active);
        if (!vp || prop(active, "selectionCount").toInt() != 1 || prop(vp, "moving").toBool() || !visibleSelection(active) || !frame()) return;
        p.projection = projection(active); p.directory = ref(active, "activeDirectoryModel");
        p.location = prop(active, "activeLocation").toString(); p.mode = prop(active, "mode").toString();
        p.cursor = prop(active, "currentIndex").toInt(); p.selected = prop(active, "selectionCount").toInt();
        p.lead = prop(p.directory, "selectionLeadUri").toString(); p.offset = prop(vp, "contentY").toReal();
        p.columns = columnsVariant ? prop(p.projection, "columnCount").toInt() : 0;
        p.hiddenLocation = prop(p.hidden, "activeLocation").toString();
        if (!accessibleTree(true, false)) return;
        p.hiddenCursor = prop(p.hidden, "currentIndex").toInt(); p.hiddenSelected = prop(p.hidden, "selectionCount").toInt();
        if (p.offset <= 0 || p.lead.isEmpty()) { fail("nontrivial cursor/scroll precondition"); return; }
        p.stage = 13; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (p.stage == 13) {
        if (!needle || !prop(needle, "activeFocus").toBool() || !frame()) return;
        type("keep-");
        if (!prop(bar, "draftPending").toBool()) { fail("pending draft precondition"); return; }
        p.stage = 131; return;
    }
    if (p.stage == 131) {
        // Establish the scroll baseline after the filter has removed child/ and
        // the real viewport has clamped/polished. A changed listing is not loss.
        if (prop(bar, "draftPending").toBool() || !ready(active) || !frame()) return;
        if (QJsonDocument::fromJson(filterState(p.directory).toUtf8()).object().value("text").toString() != "keep-") return;
        auto* vp = viewport(active);
        if (!vp || prop(vp, "moving").toBool()) return;
        // A changed filter may reset the viewport independently of split. Establish
        // a new visible selection/scroll baseline through actual input afterwards.
        // Columns may retain its scroll after filtering: row zero need not be
        // instantiated or visible. Enter the actual viewport, then use Home.
        if (!click(vp)) { fail("filtered viewport unavailable"); return; }
        key(Qt::Key_Home);
        p.stage = 132; key(Qt::Key_PageDown); key(Qt::Key_PageDown); return;
    }
    if (p.stage == 132) {
        auto* vp = viewport(active);
        if (!vp || prop(vp, "moving").toBool() || !visibleSelection(active) || !frame()) return;
        p.cursor = prop(active, "currentIndex").toInt(); p.offset = prop(vp, "contentY").toReal();
        p.lead = prop(p.directory, "selectionLeadUri").toString();
        p.selected = prop(active, "selectionCount").toInt();
        if (p.offset <= 0) { fail("filtered nontrivial scroll precondition"); return; }
        p.stage = 133; key(Qt::Key_K, Qt::ControlModifier); return;
    }
    if (p.stage == 133) {
        if (!prop(needle, "activeFocus").toBool() || !frame()) return;
        // Controlled same-stack repeat draft and close before debounce. The
        // resulting filter is identical, so scroll equality has a stable oracle.
        key(Qt::Key_A, Qt::ControlModifier); type("keep-");
        if (!prop(bar, "draftPending").toBool()) { fail("repeat pending draft precondition"); return; }
        p.stage = 14; if (!click(object(root, "splitPanelButton"))) fail("physical close button unavailable"); return;
    }
    if (p.stage == 14 || p.stage == 16) {
        const bool reopened = p.stage == 16;
        if (prop(root, "splitOpen").toBool() != reopened || !frame()) return;
        auto* keptItem = qobject_cast<QQuickItem*>(p.kept.data());
        auto* hiddenItem = qobject_cast<QQuickItem*>(p.hidden.data());
        if (!p.primary || !p.secondary || primary != p.primary || secondary != p.secondary || active != p.kept
            || projection(active) != p.projection || ref(active, "activeDirectoryModel") != p.directory
            || prop(active, "activeLocation").toString() != p.location || prop(active, "mode").toString() != p.mode
            || prop(active, "currentIndex").toInt() != p.cursor || prop(active, "selectionCount").toInt() != p.selected
            || prop(p.directory, "selectionLeadUri").toString() != p.lead
            || prop(p.hidden, "activeLocation").toString() != p.hiddenLocation
            || !keptItem || !keptItem->isVisible() || !keptItem->isEnabled()
            || !hiddenItem || hiddenItem->isVisible() != reopened || hiddenItem->isEnabled() != reopened) { fail("identity/state/hidden admission mismatch"); return; }
        if (!accessibleTree(reopened, false)) return;
        auto* vp = viewport(active);
        if (!vp || !visibleSelection(active) || qAbs(prop(vp, "contentY").toReal() - p.offset) > 1
            || (columnsVariant && prop(p.projection, "columnCount").toInt() != p.columns)
            || prop(needle, "text").toString() != "keep-") {
            std::fprintf(stderr, "split scroll actual=%.2f expected=%.2f height=%.2f contentHeight=%.2f needle=%s draft=%d visibleSelection=%d\n",
                vp ? prop(vp, "contentY").toReal() : -1, p.offset, vp ? prop(vp, "height").toReal() : -1,
                vp ? prop(vp, "contentHeight").toReal() : -1, qPrintable(prop(needle, "text").toString()),
                prop(bar, "draftPending").toBool(), visibleSelection(active));
            fail("scroll/Columns/draft mismatch"); return;
        }
        const auto state = QJsonDocument::fromJson(filterState(p.directory).toUtf8()).object();
        if (state.value("text").toString() != "keep-") return;
        if (!p.grab) { p.grab = window->contentItem()->grabToImage(); return; }
        if (p.grab->image().isNull()) return;
        if (!p.grab->saveToFile(m_output + (reopened ? ".reopened.png" : ".single.png"))) { fail("capture failed"); return; }
        p.grab.clear();
        if (!reopened) { p.filter = filterState(ref(p.hidden, "activeDirectoryModel")); p.stage = 15; key(Qt::Key_A, Qt::ControlModifier); return; }
        p.stage = 17; key(Qt::Key_Escape); key(Qt::Key_Left, Qt::AltModifier); return;
    }
    if (p.stage == 15) {
        if (!frame()) return;
        if (filterState(ref(p.hidden, "activeDirectoryModel")) != p.filter || prop(p.hidden, "activeLocation").toString() != p.hiddenLocation
            || prop(p.hidden, "currentIndex").toInt() != p.hiddenCursor || prop(p.hidden, "selectionCount").toInt() != p.hiddenSelected
            || (window->activeFocusItem() && qobject_cast<QQuickItem*>(p.hidden.data())->isAncestorOf(window->activeFocusItem()))) { fail("hidden pane received keyboard/focus"); return; }
        // Ctrl+A may legitimately select the kept pane (or its filter text).
        // Preserve that new user state as the reopen baseline.
        p.cursor = prop(active, "currentIndex").toInt(); p.selected = prop(active, "selectionCount").toInt();
        p.lead = prop(p.directory, "selectionLeadUri").toString();
        if (auto* vp = viewport(active)) p.offset = prop(vp, "contentY").toReal();
        p.stage = 16; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return;
    }
    if (p.stage == 17) {
        if (!atPath(active, home + prefix + "a") || !frame()) return;
        p.stage = 18; key(Qt::Key_Right, Qt::AltModifier); return;
    }
    if (p.stage == 18) {
        if (prop(active, "activeLocation").toString() != p.location || !frame()) return;
        p.stage = 19; if (!click(object(root, "splitPanelButton"))) fail("final close unavailable"); return;
    }
    if (p.stage == 19 || p.stage == 21) {
        const bool reopened = p.stage == 21;
        if (prop(root, "splitOpen").toBool() != reopened || !frame()) return;
        if (!accessibleTree(reopened, false)) return;
        if (!click(viewport(active))) { fail("accessible kept viewport click unavailable"); return; }
        key(Qt::Key_Home); key(Qt::Key_Down);
        ++p.stage; return;
    }
    if (p.stage == 20 || p.stage == 22) {
        if (!frame()) return;
        if (!accessibleTree(p.stage == 22, true)) return;
        if (p.stage == 20) { p.stage = 21; key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier); return; }
        std::fprintf(stderr, "PASS split-retention: physical split/close/reopen; QPointer FileView/projection/model identity; history, mode, draft, selection, cursor, scroll, hidden input admission, native QAccessible hidden state isolation/exposure and kept focus after close/reopen (pane=%s mode=%s). LIMIT: no hidden-node omission, job completion, AT-SPI D-Bus/Orca or natural debounce race claim.\n", primaryVariant ? "primary" : "secondary", qPrintable(p.mode));
        p.stage = -1; QCoreApplication::exit(0); return;
    }
    return;
}
