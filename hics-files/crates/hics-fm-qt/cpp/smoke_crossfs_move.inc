// Pointer-driven cross-FS fixture; disk/journal assertions belong to the Python driver.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CROSSFS_MOVE") == 1) {
    struct CrossFsMoveState { int stage = 0, reported = -1; QString review; QElapsedTimer elapsed, sent; QSharedPointer<QQuickItemGrabResult> grab; };
    static CrossFsMoveState cross;
    if (cross.stage != 9) {
        if (!cross.elapsed.isValid()) cross.elapsed.start();
        if (cross.reported != cross.stage) { cross.reported = cross.stage; std::fprintf(stderr, "crossfs pointer stage=%d\n", cross.stage); }
        auto fail = [&](const char* why) { std::fprintf(stderr, "crossfs pointer move stage=%d: %s\n", cross.stage, why); finishSmoke(870); };
        if (cross.elapsed.elapsed() > 60000) { fail("bounded move/picker readiness"); return; }
        auto tick = [&] { QTimer::singleShot(30, this, &SmokeProbe::check); };
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        auto* dialog = root->findChild<QObject*>("moveDialog");
        auto* destination = root->findChild<QObject*>("moveDestinationModel");
        if (!view || !viewport || (cross.stage >= 2 && (!dialog || !destination))) { fail("missing product view/picker"); return; }
        auto clickItem = [&](QQuickItem* item) {
            if (!item || !item->isVisible() || !item->isEnabled() || item->width() <= 0 || item->height() <= 0) return false;
            const auto rect = item->mapRectToScene(item->boundingRect());
            if (!QRectF(0, 0, window->width(), window->height()).contains(rect.center())) return false;
            const auto point = rect.center();
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            move.setTimestamp(cross.elapsed.elapsed() + 1); QCoreApplication::sendEvent(window, &move);
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            press.setTimestamp(cross.elapsed.elapsed() + 2); QCoreApplication::sendEvent(window, &press);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            release.setTimestamp(cross.elapsed.elapsed() + 3); QCoreApplication::sendEvent(window, &release);
            return true;
        };
        auto click = [&](const char* name) { return clickItem(root->findChild<QQuickItem*>(QString::fromLatin1(name))); };
        std::function<QQuickItem*(QQuickItem*, const QString&)> visualItem;
        visualItem = [&](QQuickItem* parent, const QString& name) -> QQuickItem* {
            if (!parent) return nullptr;
            if (parent->objectName() == name) return parent;
            for (auto* child : parent->childItems())
                if (auto* found = visualItem(child, name)) return found;
            return nullptr;
        };
        auto clickReveal = [&](const char* targetName) {
            auto* item = visualItem(window->contentItem(), QString::fromLatin1(targetName));
            auto* scroll = root->findChild<QQuickItem*>("recoveryScroll");
            auto* flick = scroll ? qobject_cast<QQuickItem*>(scroll->property("contentItem").value<QObject*>()) : nullptr;
            if (!item || !flick || !item->isVisible() || !item->isEnabled()) return false;
            if (flick->property("moving").toBool() || flick->property("flicking").toBool()) return false;
            const auto visible = flick->mapRectToScene(flick->boundingRect());
            const auto rect = item->mapRectToScene(item->boundingRect());
            if (visible.contains(rect)) return clickItem(item);
            const QPointF point(visible.left() + 2, visible.center().y());
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            move.setTimestamp(cross.elapsed.elapsed() + 1); QCoreApplication::sendEvent(window, &move);
            QWheelEvent wheel(point, point, QPoint(), QPoint(0, rect.bottom() > visible.bottom() ? -120 : 120), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            wheel.setTimestamp(cross.elapsed.elapsed() + 2); QCoreApplication::sendEvent(window, &wheel);
            return false;
        };
        auto clickRestore = [&] { return clickReveal("restoreRetainedSource"); };
        const auto source = qEnvironmentVariable("HICS_FM_TEST_CROSSFS_SOURCE");
        const auto target = qEnvironmentVariable("HICS_FM_TEST_CROSSFS_TARGET");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!projection || source.isEmpty() || target.isEmpty()) { fail("missing isolated fixture"); return; }
        if (cross.stage == 0) {
            int selected = -1;
            for (int i = 0; i < projection->rowCount(); ++i)
                if (projection->data(projection->index(i, 0), FolderModelShim::UriRole).toString() == source) selected = i;
            QQuickItem* item = nullptr;
            if (selected < 0 || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, selected)) || !item) { tick(); return; }
            if (!clickItem(item)) { fail("source delegate not clickable"); return; }
            cross.stage = 1; tick(); return;
        }
        if (cross.stage == 1) {
            if (model->property("selectedCount").toInt() != 1 || !click("moveToButton")) { fail("selection or visible Move action"); return; }
            cross.stage = 2; tick(); return;
        }
        if (cross.stage == 2) {
            if (!dialog->property("opened").toBool() || destination->property("busy").toBool()) { tick(); return; }
            auto* input = root->findChild<QQuickItem*>("moveDestinationInput");
            if (!clickItem(input)) { fail("destination address not clickable"); return; }
            QKeyEvent press(QEvent::KeyPress, Qt::Key_A, Qt::ControlModifier); QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_A, Qt::ControlModifier); QCoreApplication::sendEvent(window, &release);
            QInputMethodEvent text; text.setCommitString(target); QCoreApplication::sendEvent(window, &text);
            if (input->property("text").toString() != target || !click("moveOpenDestination")) { fail("real path entry/Go"); return; }
            cross.stage = 3; tick(); return;
        }
        if (cross.stage == 3) {
            if (destination->property("busy").toBool()) { tick(); return; }
            QString canonical;
            QMetaObject::invokeMethod(destination, "canonicalLocation", Q_RETURN_ARG(QString, canonical), Q_ARG(QString, destination->property("location").toString()));
            if (!destination->property("error").toString().isEmpty() || canonical != target) { fail("lossless destination URI changed"); return; }
            cross.grab = window->contentItem()->grabToImage();
            if (!cross.grab) { fail("picker visual capture unavailable"); return; }
            connect(cross.grab.data(), &QQuickItemGrabResult::ready, this, [this] {
                if (!cross.grab->image().save(m_output + ".picker.png")) { finishSmoke(871); return; }
                cross.stage = 30; QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            });
            cross.stage = 31; return;
        }
        if (cross.stage == 31) return;
        if (cross.stage == 30) {
            if (!click("moveConfirm")) { fail("real Move here click"); return; }
            cross.stage = 4; tick(); return;
        }
        if (cross.stage == 4) {
            if (dialog->property("visible").toBool() || model->property("trashing").toBool() || model->property("refreshing").toBool()) { tick(); return; }
            const auto error = model->property("trashError").toString();
            std::fprintf(stderr, "crossfs move error: %s\n", error.toUtf8().constData());
            if (model->property("trashDone").toInt() != 0 || error.isEmpty() || !error.contains(source) || !error.contains(target)) { qWarning() << error; fail("retained result counted as completed or paths missing"); return; }
            auto* banner = root->findChild<QQuickItem*>("trashErrorBanner");
            if (!banner || !banner->isVisible()) { fail("partial result invisible"); return; }
            cross.grab = window->contentItem()->grabToImage();
            connect(cross.grab.data(), &QQuickItemGrabResult::ready, this, [this] {
                if (!cross.grab->image().save(m_output + ".partial.png")) { finishSmoke(871); return; }
                cross.stage = 5; QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            });
            cross.stage = 6; return;
        }
        if (cross.stage == 6) return;
        const auto mode = qEnvironmentVariable("HICS_FM_TEST_REVIEW_NOTICE");
        if (cross.stage == 40) {
            if (!QFile::exists(m_output + ".sent")) { tick(); return; }
            if (!cross.sent.isValid()) cross.sent.start();
            auto* journal = root->findChild<QObject*>("recoveryDialog");
            auto* recovery = root->findChild<QObject*>("recoveryModel");
            if (!journal || !recovery) { fail("missing journal"); return; }
            if (mode == "open") {
                if (!journal->property("opened").toBool() || recovery->property("busy").toBool()) { tick(); return; }
                auto* item = visualItem(window->contentItem(), QStringLiteral("retainedSourceRow"));
                if (!item || !item->isVisible() || cross.sent.elapsed() < 400) { tick(); return; }
                const auto rows = QJsonDocument::fromJson(recovery->property("retained").toString().toUtf8()).object().value("items").toArray();
                if (rows.size() != 1 || rows.first().toObject().value("op").toString() != cross.review
                    || !item->property("requested").toBool() || !journal->property("confirmId").toString().isEmpty()
                    || !window->contentItem()->boundingRect().contains(item->mapToScene(QPointF(5,5)))
                    || !window->grabWindow().save(m_output + ".notice.png")) {
                    fail("wrong retained record, invisible or armed"); return;
                }
            } else {
                if (cross.sent.elapsed() < 500) { tick(); return; }
                if (journal->property("visible").toBool()) { fail("unexpected review"); return; }
            }
            cross.stage = 5;
        }
        if (cross.stage == 5) {
            const bool denied = qEnvironmentVariableIntValue("HICS_TEST_DENY_HARDLINK")==1;
            if (denied && !model->property("trashError").toString().contains("жёстких ссылок")) {
                fail("missing hardlink warning");return;
            }
            if (projection->rowCount() != (denied ? 2 : 1)) {
                std::fprintf(stderr, "retention rowCount=%d denied=%d\n", projection->rowCount(), denied ? 1 : 0);
                for (int i = 0; i < projection->rowCount(); ++i)
                    std::fprintf(stderr, "row %d: %s\n", i, projection->data(projection->index(i, 0), FolderModelShim::UriRole).toString().toUtf8().constData());
                fail("unexpected source model projection after retention");
                return;
            }
            if (!mode.isEmpty() && !cross.sent.isValid()) {
                auto* banner = root->findChild<QQuickItem*>("trashErrorBanner");
                cross.review = banner->property("reviewOp").toString();
                if (cross.review.isEmpty() != denied) { fail("incorrect review identity"); return; }
                if (mode == "dismiss" && !click("closeOperationError")) { fail("cannot dismiss"); return; }
                if (mode == "blocked") {
                    auto* other = root->findChild<QObject*>("patternDialog");
                    if (!other || !QMetaObject::invokeMethod(other, "open") || !other->property("visible").toBool()) {
                        fail("modal missing"); return;
                    }
                }
                QFile ready(m_output + ".ready");
                if (!ready.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { fail("ready marker"); return; }
                cross.stage = 40; tick(); return;
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_CROSSFS_RESTORE") == 1) {
                if (mode.isEmpty() && !click("errorOperationJournal")) { fail("restore journal action unavailable"); return; }
                cross.stage = 7; tick(); return;
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_CROSSFS_PURGE") == 1) {
                if (mode.isEmpty() && !click("errorOperationJournal")) { fail("purge journal action unavailable"); return; }
                cross.stage = 20; tick(); return;
            }
            // The independent driver checks the source/target bytes and exact journal
            // result, including the retained location. This is a partial move, never PASS OPS-041.
            m_expected = projection->rowCount();
            std::fprintf(stderr, "PASS crossfs actual pointer selection, destination entry/Go/confirm, lossless URI and explicit partial zero-completed move\n");
            cross.stage = 9;
        }
        if (cross.stage >= 20 && cross.stage <= 25) {
            auto* journal = root->findChild<QObject*>("recoveryDialog");
            auto* recovery = root->findChild<QObject*>("recoveryModel");
            if (!journal || !recovery || (cross.stage != 25 && (!journal->property("opened").toBool() || recovery->property("busy").toBool()))) { tick(); return; }
            const auto history = QJsonDocument::fromJson(recovery->property("retained").toString().toUtf8()).object();
            const auto items = history.value("items").toArray();
            if (items.size() != 1) { qWarning() << history; fail("purge retained record missing"); return; }
            const auto row = items.first().toObject();
            if (cross.stage == 20) {
                if (row.value("reviewed").toBool() || row.value("can_purge").toBool()) { fail("purge offered before review"); return; }
                if (!clickReveal("reviewRetainedSource")) { tick(); return; }
                cross.stage = 21; tick(); return;
            }
            if (cross.stage == 21) {
                if (!clickReveal("reviewRetainedSource")) { tick(); return; }
                cross.stage = 22; tick(); return;
            }
            if (cross.stage == 22) {
                if (!row.value("reviewed").toBool() || !row.value("can_purge").toBool()) { qWarning() << history; fail("reviewed retained payload not purgeable"); return; }
                if (!clickReveal("purgeRetainedSource")) { tick(); return; }
                cross.stage = 23; tick(); return;
            }
            if (cross.stage == 23) {
                if (!clickReveal("purgeRetainedSource")) { tick(); return; }
                cross.stage = 24; tick(); return;
            }
            if (cross.stage == 24) {
                if (!row.value("purged").toBool() || row.value("can_restore").toBool() || row.value("can_purge").toBool()
                    || !recovery->property("error").toString().isEmpty() || recovery->property("restoreStatus").toString().isEmpty()) {
                    qWarning() << recovery->property("error") << items; fail("purge not durably confirmed in UI"); return;
                }
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &press);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &release);
                cross.stage = 25; tick(); return;
            }
            if (cross.stage == 25) {
                std::fprintf(stderr, "stage25 rows=%d refreshing=%d\n", projection->rowCount(), model->property("refreshing").toBool() ? 1 : 0);
                if (projection->rowCount() != 1 || model->property("refreshing").toBool()) { tick(); return; }
                auto* banner = root->findChild<QQuickItem*>("trashErrorBanner");
                if (!banner || banner->isVisible()) { fail("purged source still advertised as retained"); return; }
                m_expected = 1;
                std::fprintf(stderr, "PASS crossfs actual pointer move, explicit review and permanent purge, durable purged history; destination copy kept\n");
                cross.stage = 9;
            }
        }
        if (cross.stage == 7 || cross.stage == 8) {
            auto* journal = root->findChild<QObject*>("recoveryDialog");
            auto* recovery = root->findChild<QObject*>("recoveryModel");
            if (!journal || !recovery || !journal->property("opened").toBool() || recovery->property("busy").toBool()) { tick(); return; }
            const auto history = QJsonDocument::fromJson(recovery->property("retained").toString().toUtf8()).object();
            const auto items = history.value("items").toArray();
            if (items.size() != 1 || !items.first().toObject().value("can_restore").toBool()) { qWarning() << history; fail("real retained record has no restore capability"); return; }
            if (!clickRestore()) { tick(); return; }
            cross.stage = cross.stage == 7 ? 8 : 10; tick(); return;
        }
        if (cross.stage == 10) {
            auto* recovery = root->findChild<QObject*>("recoveryModel");
            if (!recovery || recovery->property("busy").toBool()) { tick(); return; }
            const auto items = QJsonDocument::fromJson(recovery->property("retained").toString().toUtf8()).object().value("items").toArray();
            if (items.size() != 1 || !items.first().toObject().value("restored").toBool()
                || items.first().toObject().value("can_restore").toBool() || !recovery->property("error").toString().isEmpty()
                || recovery->property("restoreStatus").toString().isEmpty()) { qWarning() << recovery->property("error") << items; fail("restore result not durably confirmed in UI"); return; }
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier); QCoreApplication::sendEvent(window, &release);
            cross.stage = 11; tick(); return;
        }
        if (cross.stage == 11) {
            if (projection->rowCount() != 2 || model->property("refreshing").toBool()) { tick(); return; }
            auto* banner = root->findChild<QQuickItem*>("trashErrorBanner");
            if (!banner || banner->isVisible()) { fail("restored payload still advertised as retained"); return; }
            m_expected = 2;
            std::fprintf(stderr, "PASS crossfs actual pointer move, explicit two-step source restore, durable restored history and live source return; destination copy kept\n");
            cross.stage = 9;
        }
    }
}
