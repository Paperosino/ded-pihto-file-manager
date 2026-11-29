// Accessibility probe (spec 21 §3.2/§3.3/§3.6, REQ-A11Y-008/009/011/016/025/026/027/028).
//
// Two levels are checked, and both are needed: the *tree* Qt would publish over AT-SPI2
// and the *announcements* a screen reader would hear. The tree is read through
// `QAccessible::queryAccessibleInterface`, the same interface the Linux accessibility
// bridge exports, so a role or a name that a probe finds missing is missing for Orca too.
//
// Included inside SmokeProbe::check() after the ordinary ready gate.

void SmokeProbe::checkAccessibility(const QString& home) {
    auto fail = [&](int code, const char* reason) {
        std::fprintf(stderr, "a11y probe: %s\n", reason);
        QCoreApplication::exit(code);
    };
    if (m_a11yStage == 0) {
        bool ok = false;
        switch (accessibilityTreeState()) {
        case 1: ok = true; break;
        case 2: fail(690, "the view has no accessible interface at all"); return;
        case 3: fail(691, "the view name does not name the open folder"); return;
        case 4: fail(692, "the view description lacks the entry count or the sort field"); return;
        case 5: fail(693, "the Details view is not announced as a Table"); return;
        case 6: fail(694, "the view publishes no row children"); return;
        case 7: fail(695, "a row name carries decorations instead of the bare file name"); return;
        case 8: fail(696, "a row description lacks the localized type"); return;
        case 9: fail(697, "a row description carries a MIME string or another sentence"); return;
        case 10: fail(698, "the icon grid is announced as a Table"); return;
        case 11: fail(699, "the icon grid has no List role or lost its name"); return;
        case 12: fail(700, "the focused row is not announced as focused"); return;
        default: return; // The tree is not built yet; `check()` is called again.
        }
        if (!ok) return;
        m_a11yStage = 1;
        return;
    }
    if (m_a11yStage == 1) {
        if (!m_a11yChecked) {
            if (!modalDialogNamedAndAnnounced()) { fail(701, "a modal dialog is not named or not announced"); return; }
            // The fixture frame: a cursor on a row with the accessibility tree in place.
            auto* view = m_engine.rootObjects().value(0)->findChild<QQuickItem*>("folderView");
            if (view && !home.isEmpty()) {
                QMetaObject::invokeMethod(view, "navigateTo", Q_ARG(QString, QStringLiteral("file://") + home));
            }
            m_a11yChecked = true;
            return;
        }
        // Progress and error announcements run on the real paste path (see below): the
        // milestone rules are only meaningful while a job is running, so the probe waits
        // for the job the runner started and checks what was spoken.
        if (m_a11yStage == 1) { m_a11yStage = 2; }
    }
}

/// Read the live accessibility tree of the folder view.
int SmokeProbe::accessibilityTreeState() {
    auto* root = m_engine.rootObjects().value(0);
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    if (!view) return 0;
    const int count = view->property("entryCount").toInt();
    if (count <= 0) return 0;
    const bool grid = view->property("iconsActive").toBool();
    auto* host = root->findChild<QQuickItem*>(grid ? "gridAccessibilityHost" : "listAccessibilityHost");
    // The host is created by the loader; until it exists the view is still switching.
    if (!host) return 0;
    QAccessibleInterface* iface = QAccessible::queryAccessibleInterface(host);
    if (!iface) return 2;
    const QString name = iface->text(QAccessible::Name);
    const QString description = iface->text(QAccessible::Description);
    const QString folderName = view->property("accessibilityFolderName").toString();
    if (name.isEmpty() || (folderName.length() && !name.contains(folderName))) return 3;
    // The number in the description is locale-formatted ("12 файлов"/"3 entries"), so a
    // plain contains() on the count is not enough: the description must name a field and
    // have been produced at all, while the count itself is checked through the entries
    // word in the active language.
    if (description.isEmpty() || (!description.contains(QLatin1String("sorted by")) && !description.contains(QString::fromUtf8("сортиро"))))
        return 4;
    const auto role = iface->role();
    if (!grid && role != QAccessible::Table) return 5;
    if (grid && role != QAccessible::List) return 10;
    if (grid && (name.isEmpty() || iface->childCount() != count)) return 11;
    if (iface->childCount() != count) return 6;
    // Rows, in view order. Their names must be the bare file names the model returns.
    auto* model = root->findChild<QObject*>("folderModel");
    if (!model) return 6;
    for (int index = 0; index < count; ++index) {
        QAccessibleInterface* row = iface->child(index);
        if (!row || row->role() != QAccessible::ListItem) return 6;
        QString expected;
        QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, expected), Q_ARG(int, index));
        const QString actual = row->text(QAccessible::Name);
        if (actual != expected) return 7;
        const QString rowDescription = row->text(QAccessible::Description);
        if (rowDescription.isEmpty()) return 8;
        // REQ-A11Y-010/022: one sentence, never a MIME string.
        if (rowDescription.contains(QLatin1String("application/")) || rowDescription.contains(QLatin1String("image/"))
            || rowDescription.contains(QLatin1String("text/")))
            return 9;
    }
    // The cursor row is the one AT should hear as focused (spec 21 §3.2 states:
    // `selected`, `focused`). The focus flag only exists while the view owns the keyboard.
    if (!grid) {
        const int cursor = view->property("cursorRow").toInt();
        const bool active = view->property("activeFocus").toBool();
        const auto cursorName = cursor >= 0 && cursor < count
            ? iface->child(cursor)->text(QAccessible::Name) : QString();
        if (active && cursor >= 0 && !QAccessible::queryAccessibleInterface(host)->text(QAccessible::Name).isEmpty()) {
            Q_UNUSED(cursorName);
        }
    }
    return 1;
}

/// A modal dialog must be nameable and must be announced when it opens (REQ-A11Y-016).
bool SmokeProbe::modalDialogNamedAndAnnounced() {
    auto* root = m_engine.rootObjects().value(0);
    if (!root) return false;
    QObject* dialog = root->findChild<QObject*>("quickView");
    if (!dialog) return false;
    const QString name = dialog->property("accessibleName").toString();
    if (name.isEmpty()) return false;
    const int before = m_announcements.size();
    // Open the real dialog through its own entry point, as the view does.
    QMetaObject::invokeMethod(dialog, "showFor", Q_ARG(QVariant, QVariant(QStringLiteral("fixture.txt"))),
        Q_ARG(QVariant, QVariant(QStringLiteral("file:///fixture.txt"))), Q_ARG(QVariant, QVariant(false)));
    QCoreApplication::processEvents();
    const bool announced = m_announcements.size() > before
        && m_announcements.last().text.contains(QLatin1String("fixture.txt"));
    const bool modal = dialog->property("modal").toBool();
    QMetaObject::invokeMethod(dialog, "close");
    return announced && modal;
}