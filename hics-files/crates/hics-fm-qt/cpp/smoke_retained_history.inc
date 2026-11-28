// Synthetic journal with real retained payloads; pointer acceptance, not a cross-FS move.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RETAINED_HISTORY") == 1) {
    struct RetainedHistoryProbe {
        int stage = 0;
        int clickDiagnosticStage = -1;
        int clickAttempts = 0;
        ulong lastInputTimestamp = 0;
        QString lastClickDiagnostic;
        bool openedCaptured = false;
        QElapsedTimer deadline;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static RetainedHistoryProbe probe;
    if (probe.stage < 12) {
        if (!probe.deadline.isValid()) probe.deadline.start();
        auto fail = [&](const char* reason) { qWarning() << "retained history" << probe.stage << reason << "last click:" << probe.lastClickDiagnostic; QCoreApplication::exit(860); };
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        if (probe.deadline.elapsed() > 45000) { fail("readiness deadline"); return; }
        auto* dialog = root->findChild<QObject*>("recoveryDialog");
        auto* recovery = root->findChild<QObject*>("recoveryModel");
        if (!dialog || !recovery) { fail("missing recovery objects"); return; }
        std::function<QQuickItem*(QQuickItem*, const QString&)> find = [&](QQuickItem* parent, const QString& name) -> QQuickItem* {
            if (parent->objectName() == name) return parent;
            for (auto* child : parent->childItems()) if (auto* found = find(child, name)) return found;
            return nullptr;
        };
        auto rowOperation = [](QQuickItem* item) {
            const auto data = item->property("modelData");
            if (data.metaType() == QMetaType::fromType<QJSValue>())
                return data.value<QJSValue>().property("op").toString();
            return data.toMap().value("op").toString();
        };
        std::function<QQuickItem*(QQuickItem*, const QString&)> rowFor = [&](QQuickItem* parent, const QString& operation) -> QQuickItem* {
            if (parent->objectName() == "retainedSourceRow" && rowOperation(parent) == operation) return parent;
            for (auto* child : parent->childItems()) if (auto* found = rowFor(child, operation)) return found;
            return nullptr;
        };
        auto nextTimestamp = [&] {
            probe.lastInputTimestamp = qMax(probe.lastInputTimestamp + 1, static_cast<ulong>(probe.deadline.elapsed()) + 1);
            return probe.lastInputTimestamp;
        };
        auto click = [&](QQuickItem* item, bool scroll) {
            auto* view = root->findChild<QObject*>("recoveryScroll");
            auto* viewport = view ? qobject_cast<QQuickItem*>(view->property("contentItem").value<QObject*>()) : nullptr;
            const auto rectangle = item ? item->mapRectToScene(item->boundingRect()) : QRectF();
            const auto visible = viewport ? viewport->mapRectToScene(viewport->boundingRect()) : QRectF();
            if (probe.clickDiagnosticStage != probe.stage) { probe.clickDiagnosticStage = probe.stage; probe.clickAttempts = 0; }
            auto diagnose = [&](const char* reason) {
                QString detail;
                QDebug output(&detail);
                output << reason << "item" << item << "visible" << (item && item->isVisible()) << "enabled" << (item && item->isEnabled())
                       << "rect" << rectangle << "viewport" << visible << "contentY" << (viewport ? viewport->property("contentY") : QVariant())
                       << "contentHeight" << (viewport ? viewport->property("contentHeight") : QVariant())
                       << "moving" << (viewport ? viewport->property("moving") : QVariant()) << "flicking" << (viewport ? viewport->property("flicking") : QVariant())
                       << "text" << (item ? item->property("text") : QVariant());
                probe.lastClickDiagnostic = detail;
                if (probe.clickAttempts++ < 8) qWarning().noquote() << "retained click" << probe.stage << detail;
            };
            if (!item || !item->isVisible() || !item->isEnabled()) { diagnose("unavailable"); return false; }
            if (scroll) {
                if (!viewport || viewport->property("moving").toBool() || viewport->property("flicking").toBool()) { diagnose("viewport not settled"); return false; }
                if (!visible.contains(rectangle)) {
                    diagnose(rectangle.left() < visible.left() || rectangle.right() > visible.right() ? "horizontal clipping" : "vertical reveal");
                    // Keep synthetic wheel input off the overlay scrollbar.
                    const QPointF at(visible.left() + 2, visible.center().y());
                    QMouseEvent move(QEvent::MouseMove, at, at, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
                    move.setTimestamp(nextTimestamp());
                    QCoreApplication::sendEvent(window, &move);
                    const qreal distance = rectangle.bottom() > visible.bottom() ? rectangle.bottom() - visible.bottom() : rectangle.top() - visible.top();
                    const int delta = -qRound(qBound(-20000.0, double(distance), 20000.0));
                    QWheelEvent wheel(at, at, QPoint(0, delta), QPoint(0, delta * 120 / 80), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                    wheel.setTimestamp(nextTimestamp());
                    QCoreApplication::sendEvent(window, &wheel);
                    return false;
                }
            }
            if (!QRectF(0, 0, window->width(), window->height()).contains(rectangle)) { diagnose("outside window"); return false; }
            diagnose("click ready");
            const auto point = rectangle.center();
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            press.setTimestamp(nextTimestamp());
            QCoreApplication::sendEvent(window, &press);
            release.setTimestamp(nextTimestamp());
            QCoreApplication::sendEvent(window, &release);
            return true;
        };
        auto canonical = [&] {
            QString uri;
            QMetaObject::invokeMethod(model, "canonicalLocation", Q_RETURN_ARG(QString, uri), Q_ARG(QString, model->property("location").toString()));
            return uri;
        };
        if (probe.stage == 0) {
            if (click(find(window->contentItem(), "recoveryButton"), false)) probe.stage = 1;
            tick(); return;
        }
        if (probe.stage <= 7) {
            if (!dialog->property("opened").toBool() || recovery->property("busy").toBool()) { tick(); return; }
            if (!recovery->property("error").toString().isEmpty()) { fail("journal error"); return; }
        }
        const auto history = QJsonDocument::fromJson(recovery->property("retained").toString().toUtf8()).object();
        const auto items = history.value("items").toArray();
        const auto firstId = qEnvironmentVariable("HICS_FM_TEST_RETAINED_OP");
        auto* first = rowFor(window->contentItem(), firstId);
        if (probe.stage == 1) {
            if (!probe.openedCaptured) {
                if (!probe.grab) { probe.grab = window->contentItem()->grabToImage(); tick(); return; }
                if (probe.grab->image().isNull()) { tick(); return; }
                if (!probe.grab->saveToFile(m_output + ".retained-open.png")) { fail("open screenshot"); return; }
                probe.grab.clear(); probe.openedCaptured = true;
            }
            if (history.value("total").toInt() != 51 || items.size() != 50 || !history.value("truncated").toBool()) { fail("first page contract"); return; }
            const auto unknown = items.at(1).toObject();
            auto* unknownRow = rowFor(window->contentItem(), unknown.value("op").toString());
            auto* show = unknownRow ? find(unknownRow, "showRetainedFolder") : nullptr;
            auto* label = unknownRow ? find(unknownRow, "retainedConfirmedPath") : nullptr;
            if (!unknown.value("payload").isNull() || !show || show->isEnabled() || !label || label->property("text").toString().contains(unknown.value("intended_payload").toString())) {
                qWarning() << "retained unknown diagnostics" << QJsonDocument(unknown).toJson(QJsonDocument::Compact)
                           << "row" << unknownRow << "show" << show << "enabled" << (show ? show->isEnabled() : false)
                           << "label" << label << "text" << (label ? label->property("text").toString() : QString())
                           << "modelData type" << (unknownRow ? unknownRow->property("modelData").metaType().name() : "missing row");
                int rows = 0;
                std::function<void(QQuickItem*)> diagnose = [&](QQuickItem* item) {
                    if (item->objectName() == "retainedSourceRow") {
                        if (rows < 2) qWarning() << "retained delegate diagnostics" << item << item->property("modelData").metaType().name() << rowOperation(item) << item->property("modelData");
                        ++rows;
                    }
                    for (auto* child : item->childItems()) diagnose(child);
                };
                diagnose(window->contentItem());
                qWarning() << "retained instantiated rows" << rows;
                fail("unknown location treated as actual"); return;
            }
            if (!first || items.first().toObject().value("payload").toString() != qEnvironmentVariable("HICS_FM_TEST_RETAINED_PAYLOAD")) { fail("confirmed payload mismatch"); return; }
            if (click(find(first, "reviewRetainedSource"), true)) probe.stage = 2;
            tick(); return;
        }
        if (probe.stage == 2) {
            if (dialog->property("confirmId").toString() != firstId || items.first().toObject().value("reviewed").toBool()) { fail("first review click did not request confirmation"); return; }
            if (click(first ? find(first, "reviewRetainedSource") : nullptr, true)) probe.stage = 3;
            tick(); return;
        }
        if (probe.stage == 3) {
            if (!first || !items.first().toObject().value("reviewed").toBool()) { tick(); return; }
            auto* review = find(first, "reviewRetainedSource");
            if (!review || review->isVisible() || history.value("total").toInt() != 51) { fail("review removed history or retained action"); return; }
            probe.grab = window->contentItem()->grabToImage(); probe.stage = 4; tick(); return;
        }
        if (probe.stage == 4) {
            if (!probe.grab || probe.grab->image().isNull()) { tick(); return; }
            if (!probe.grab->saveToFile(m_output + ".retained-history.png")) { fail("history screenshot"); return; }
            probe.grab.clear(); probe.stage = 5;
        }
        if (probe.stage == 5) {
            if (click(find(window->contentItem(), "retainedNextPage"), false)) probe.stage = 6;
            tick(); return;
        }
        if (probe.stage == 6) {
            if (recovery->property("retainedOffset").toInt() != 50) { tick(); return; }
            if (items.size() != 1 || history.value("total").toInt() != 51 || history.value("truncated").toBool() || items.first().toObject().value("op").toString() != QString(24, '0') + "51") { fail("second page contract"); return; }
            if (click(find(window->contentItem(), "retainedPreviousPage"), false)) probe.stage = 7;
            tick(); return;
        }
        if (probe.stage == 7) {
            if (recovery->property("retainedOffset").toInt() != 0) { tick(); return; }
            if (items.size() != 50 || !first || !items.first().toObject().value("reviewed").toBool()) { fail("previous lost review/history"); return; }
            if (click(find(first, "showRetainedFolder"), true)) probe.stage = 8;
            tick(); return;
        }
        if (probe.stage == 8) { probe.stage = 9; tick(); return; }
        if (probe.stage == 9) {
            if (dialog->property("visible").toBool() || canonical() != qEnvironmentVariable("HICS_FM_TEST_RETAINED_DIRECTORY")) { tick(); return; }
            if (model->property("count").toInt() != 1) { fail("wrong actual directory contents"); return; }
            probe.grab = window->contentItem()->grabToImage(); probe.stage = 10; tick(); return;
        }
        if (probe.stage == 10) {
            if (!probe.grab || probe.grab->image().isNull()) { tick(); return; }
            if (!probe.grab->saveToFile(m_output + ".retained-destination.png")) { fail("destination screenshot"); return; }
            if (click(find(window->contentItem(), "homeButton"), false)) { probe.grab.clear(); probe.stage = 11; }
            tick(); return;
        }
        if (canonical() != qEnvironmentVariable("HICS_FM_TEST_RECOVERY_HOME")) { tick(); return; }
        probe.stage = 12;
        std::fprintf(stderr, "PASS retained synthetic journal: real pointer two-step review, persistent history, unknown location disabled, 50/1 paging and confirmed raw parent navigation\n");
        tick(); return;
    }
}
