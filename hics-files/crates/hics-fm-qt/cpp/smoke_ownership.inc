// Included in SmokeProbe::check after the real Properties panel opens.
// The launcher provides a disposable HOME and an intentionally unusable bus.
if (qEnvironmentVariableIsSet("HICS_FM_TEST_OWNERSHIP")) {
    static int stage = 0;
    static bool waiting = false;
    if (waiting) return;
    auto next = [&](int to) {
        stage = to;
        waiting = true;
        QTimer::singleShot(150, this, [this] { waiting = false; check(); });
    };
    auto fail = [&](const char* reason) {
        qWarning() << "ownership probe" << stage << reason;
        window->grabWindow().save(m_output + ".failure.png");
        finishSmoke(969);
    };
    const auto scenario = qEnvironmentVariable("HICS_FM_TEST_OWNERSHIP");
    const auto blocked = QDir::homePath() + "/../blocked";
    const auto address = "unix:path=" + QDir::cleanPath(blocked) + "/bus";
    if ((scenario != "cancel" && scenario != "unavailable")
        || !QFileInfo(blocked).isFile() || QFileInfo(blocked).isSymLink()
        || qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS") != address
        || qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS") != address
        || !QDir::homePath().startsWith("/var/tmp/")
        || metadata->property("requestedUri").toString() != QUrl::fromLocalFile(QDir::homePath() + "/file2.txt").toString(QUrl::FullyEncoded)
        || metadata->property("ownershipIdentity").toString().isEmpty()) {
        fail("fixture or bus isolation"); return;
    }
    // Popup content is reparented into the overlay's visual tree.
    auto findVisible = [](auto&& self, QQuickItem* parent, const QString& name) -> QQuickItem* {
        if (!parent || !parent->isVisible()) return nullptr;
        if (parent->objectName() == name) return parent;
        for (auto* child : parent->childItems())
            if (auto* match = self(self, child, name)) return match;
        return nullptr;
    };
    auto item = [&](const char* name) {
        return findVisible(findVisible, window->contentItem(), QString::fromLatin1(name));
    };
    auto visible = [&](QQuickItem* target) {
        if (!target || target->window() != window || !target->isVisible()
            || target->width() <= 0 || target->height() <= 0) return false;
        const auto rect = target->mapRectToScene(QRectF(0, 0, target->width(), target->height()));
        if (!window->contentItem()->boundingRect().contains(rect)) return false;
        for (auto* parent = target; parent; parent = parent->parentItem()) {
            if (parent->opacity() < .95 || !parent->isVisible()) return false;
            if (parent->clip() && !parent->mapRectToScene(parent->clipRect()).adjusted(-1, -1, 1, 1).contains(rect))
                return false;
        }
        return true;
    };
    auto click = [&](QQuickItem* target) {
        if (!visible(target) || !target->isEnabled()) return false;
        const auto point = target->mapToScene(QPointF(target->width()/2, target->height()/2));
        QMouseEvent down(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent up(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        down.setTimestamp(23000 + stage * 500);
        up.setTimestamp(down.timestamp() + 10);
        QCoreApplication::sendEvent(window, &down);
        QCoreApplication::sendEvent(window, &up);
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
        QKeyEvent down(QEvent::KeyPress, code, modifiers, text);
        QKeyEvent up(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &down);
        QCoreApplication::sendEvent(window, &up);
    };
    auto field = [&](QQuickItem* target, const char* label) {
        if (!visible(target) || !target->hasActiveFocus() || !target->isEnabled()) return false;
        auto* accessible = QAccessible::queryAccessibleInterface(target);
        return accessible && accessible->role() == QAccessible::EditableText
            && accessible->text(QAccessible::Name) == QCoreApplication::translate("OwnershipDialog", label);
    };
    auto* trigger = item("changeOwner");
    if (stage == 0) {
        QAccessible::setActive(true);
        auto *access = item("propertiesTab1");
        if (access && !access->property("checked").toBool()) {
            next(0);
            if (!click(access)) fail("access tab");
            return;
        }
        if (!trigger || !trigger->isEnabled()) { fail("missing action"); return; }
        next(1);
        trigger->forceActiveFocus(Qt::TabFocusReason);
        return;
    }
    if (stage == 1) {
        if (!visible(trigger) || !trigger->hasActiveFocus()
            || !window->grabWindow().save(m_output + ".trigger.png")) { fail("clipped action"); return; }
        next(2);
        if (!click(trigger)) fail("action click");
        return;
    }
    auto* editor = root->findChild<QObject*>("ownershipEditor");
    if (!editor) { fail("missing editor"); return; }
    if (stage == 5) {
        if (editor->property("visible").toBool()) { next(5); return; }
        if (!visible(trigger) || !trigger->hasActiveFocus() || editor->property("submitted").toBool()
            || editor->property("pending").toBool() || !window->grabWindow().save(m_output + ".result.png")) {
            fail("Escape did not restore properties focus"); return;
        }
    } else {
        if (!editor->property("opened").toBool()) { next(stage); return; }
        auto* uid = item("ownershipUid");
        auto* gid = item("ownershipGid");
        auto* apply = item("ownershipApply");
        auto* dismiss = item("ownershipCancel");
        if (!visible(dismiss) || !dismiss->isEnabled()
            || editor->property("accessibleName").toString() != qEnvironmentVariable("HICS_FM_TEST_OWNER_TITLE")
            || item("ownershipRecursive")) { fail("editor state or locale"); return; }
        static bool checkedPicker = false;
        if (stage == 2 && !checkedPicker && qEnvironmentVariableIsSet("HICS_TEST_UID_NAME")) {
            if (!field(uid, "New owner (UID)")) { fail("initial user focus"); return; }
            next(8);
            key(Qt::Key_unknown, Qt::NoModifier, qEnvironmentVariable("HICS_TEST_UID_NAME"));
            return;
        }
        if (stage >= 8 && stage <= 13) {
            const bool user = stage < 11;
            auto *input = user ? uid : gid;
            auto *list = item(user ? "ownershipUidOptions" : "ownershipGidOptions");
            const auto name = qEnvironmentVariable(user ? "HICS_TEST_UID_NAME" : "HICS_TEST_GID_NAME");
            const auto number = qEnvironmentVariable(user ? "HICS_TEST_UID_ID" : "HICS_TEST_GID_ID");
            if (stage == 8 || stage == 11) {
                static int attempts = 0;
                if (!list || !list->property("count").toInt()) {
                    if (++attempts > 20) fail("missing account suggestions");
                    else next(stage);
                    return;
                }
                if (apply->isEnabled()) { fail("name must require selection"); return; }
                next(stage + 1);
                key(Qt::Key_Down);
            } else if (stage == 9 || stage == 12) {
                if (!list || !list->hasActiveFocus()) { fail("suggestions focus"); return; }
                next(stage + 1);
                key(Qt::Key_Return);
            } else {
                auto *confirmed = item(user ? "ownershipUidConfirmation" : "ownershipGidConfirmation");
                if (!confirmed || !input || input->property("text").toString() != number ||
                    confirmed->property("text").toString() != name + " · " + number) {
                    fail("account identity mismatch"); return;
                }
                if (user) {
                    next(11);
                    key(Qt::Key_Return);
                    key(Qt::Key_unknown, Qt::NoModifier, qEnvironmentVariable("HICS_TEST_GID_NAME"));
                } else {
                    if (!apply->isEnabled() || !window->grabWindow().save(m_output + ".accounts.png")) {
                        fail("account confirmation"); return;
                    }
                    checkedPicker = true;
                    next(2);
                    key(Qt::Key_A, Qt::ControlModifier);
                    key(Qt::Key_Backspace);
                    uid->forceActiveFocus();
                    key(Qt::Key_A, Qt::ControlModifier);
                    key(Qt::Key_Backspace);
                }
            }
            return;
        }
        if (stage == 2) {
            if (!field(uid, "New owner (UID)") || !visible(gid) || !visible(apply) || apply->isEnabled()) {
                fail("UID visibility, focus, accessible name or initial validation"); return;
            }
            key(Qt::Key_unknown, Qt::NoModifier, "42");
            next(7);
            return;
        }
        if (stage == 7) {
            if (!field(uid, "New owner (UID)") || uid->property("text").toString() != "42" || apply->isEnabled()
                || !window->grabWindow().save(m_output + ".uid.png")) { fail("UID input"); return; }
            next(3);
            key(Qt::Key_Return);
            return;
        }
        if (stage == 3) {
            if (!field(gid, "New group (GID)") || !visible(apply)) { fail("GID not revealed by Return"); return; }
            key(Qt::Key_unknown, Qt::NoModifier, "0");
            if (gid->property("text").toString() != "0" || apply->isEnabled()) { fail("zero GID"); return; }
            key(Qt::Key_A, Qt::ControlModifier);
            key(Qt::Key_unknown, Qt::NoModifier, "43");
            next(4);
            return;
        }
        if (stage == 4) {
            if (!field(gid, "New group (GID)") || gid->property("text").toString() != "43"
                || !visible(apply) || !apply->isEnabled() || !window->grabWindow().save(m_output)) {
                fail("GID input or Apply"); return;
            }
            if (scenario == "cancel") {
                next(5);
                key(Qt::Key_Escape);
            } else {
                next(6);
                if (!click(apply)) fail("Apply click");
            }
            return;
        }
        if (editor->property("pending").toBool()) { next(6); return; }
        auto* result = item("ownershipResult");
        if (!editor->property("submitted").toBool() || !visible(result)
            || result->property("text").toString() != qEnvironmentVariable("HICS_FM_TEST_OWNER_RESULT")
            || result->property("truncated").toBool() || result->property("contentHeight").toReal() > result->height() + 1
            || !dismiss->hasActiveFocus() || apply
            || !window->grabWindow().save(m_output + ".result.png")) {
            fail("missing, clipped or inaccurate unavailable result"); return;
        }
    }
    std::fprintf(stderr, "PASS ownership UI %s\n", qPrintable(scenario));
    finishSmoke(0);
    return;
}
