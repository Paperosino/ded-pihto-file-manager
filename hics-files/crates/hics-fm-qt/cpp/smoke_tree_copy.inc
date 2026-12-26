// Included inside SmokeProbe::check(), after the TREEREAL probe. This is an
// end-to-end input probe: never call Tree choose/toggle or CopyJob.start directly.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_COPY") == 1) {
    struct TreeCopyProbeState {
        int stage = 0;
        QElapsedTimer deadline;
        QString sourceUri;
        QString frozenSources;
        QByteArray original;
        QImage underlay;
        qint64 nextDiagnostic = 0;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static TreeCopyProbeState treeCopy;
    if (!m_treeCopyDone) {
        auto fail = [&](int code, const char* reason) {
            std::fprintf(stderr, "tree-copy stage=%d: %s\n", treeCopy.stage, reason);
            finishSmoke(code);
        };
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREEREAL") != 1) {
            fail(760, "requires HICS_FM_SMOKE_TREEREAL=1"); return;
        }
        if (!m_treeRealDone) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
        if (!treeCopy.deadline.isValid()) treeCopy.deadline.start();
        if (treeCopy.deadline.elapsed() > 20000) { fail(761, "20 second deadline"); return; }
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* tree = root->findChild<QQuickItem*>("treeViewport");
        auto* dialog = root->findChild<QObject*>("copyDialog");
        auto* destination = root->findChild<QObject*>("copyDestinationModel");
        auto* job = root->findChild<QObject*>("copyJob");
        if (!folder || !view || !dialog || !destination || !job) {
            fail(762, "missing product objects"); return;
        }
        // Home intentionally selects the root folder before Right expands it.
        // Only the subsequent nested selection must disappear from the root projection.
        if (treeCopy.stage == 1) {
            if (folder->property("selectedCount").toInt()!=1) { fail(763,"Home must select the first folder"); return; }
        } else if (treeCopy.stage >= 2 && folder->property("selectedCount").toInt() != 0) {
            fail(763, "nested selection leaked into root model"); return;
        }
        auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
            QKeyEvent event(QEvent::KeyPress, code, modifiers);
            QCoreApplication::sendEvent(window, &event);
            // MenuItem/AbstractButton activation completes on release. A press-only
            // Return navigated the menu but never emitted its action.
            QKeyEvent release(QEvent::KeyRelease, code, modifiers);
            QCoreApplication::sendEvent(window, &release);
        };
        auto click = [&](QQuickItem* item, Qt::MouseButton button = Qt::LeftButton, bool row = false) {
            if (!item || !item->isVisible() || !item->isEnabled() || item->width() <= 0 || item->height() <= 0) return false;
            const auto point = item->mapToScene(QPointF(row ? item->width() * .7 : item->width()/2, item->height()/2));
            if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
            QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, Qt::NoModifier);
            // Keep clicks distinct even under a fast synthetic event loop.
            const ulong timestamp = 10000 + static_cast<ulong>(treeCopy.stage) * 1000;
            press.setTimestamp(timestamp); release.setTimestamp(timestamp + 10);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            return true;
        };
        auto rows = [&] {
            QString json;
            QMetaObject::invokeMethod(folder, "treeRowsJson", Q_RETURN_ARG(QString, json));
            return QJsonDocument::fromJson(json.toUtf8()).array();
        };
        auto sources = [&] {
            QVariant result;
            if (!tree || !QMetaObject::invokeMethod(tree, "selectedSourcesJson", Q_RETURN_ARG(QVariant, result))) return QString();
            return result.toString();
        };
        auto readOriginal = [&](QByteArray& bytes) {
            // QFile(QString) cannot represent invalid UTF-8 Linux names. Decode the
            // canonical file URI directly into native bytes and retain that exact FD.
            const auto path = QByteArray::fromPercentEncoding(treeCopy.sourceUri.mid(7).toUtf8());
            const int fd = ::open(path.constData(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
            if (fd < 0) return false;
            QFile source;
            if (!source.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) { ::close(fd); return false; }
            bytes = source.read(1024 * 1024 + 1);
            return source.error() == QFileDevice::NoError && bytes.size() <= 1024 * 1024;
        };
        const auto target = QDir::homePath() + "/z-target";
        const auto copiedPath = target + "/deep.txt";
        switch (treeCopy.stage) {
        case 0: {
            if (!tree || view->property("mode").toString() != "tree") {
                view->forceActiveFocus(); key(Qt::Key_4, Qt::ControlModifier); tick(); return;
            }
            if (folder->property("count").toInt() != 4 || QFileInfo::exists(copiedPath)) {
                fail(764, "fixture must have four root entries and empty z-target"); return;
            }
            tree->forceActiveFocus(); key(Qt::Key_Home); key(Qt::Key_Right);
            treeCopy.stage = 1; tick(); return;
        }
        case 1: {
            const auto observed = rows();
            int rawIndex = -1;
            for (int i = 0; i < observed.size(); ++i) {
                const auto row = observed[i].toObject();
                if (row["depth"].toInt() == 1 && row["directory"].toBool()
                    && row["uri"].toString().contains("%FF%0A")) rawIndex = i;
            }
            if (rawIndex < 0) { tick(); return; }
            tree->forceActiveFocus(); key(Qt::Key_Home);
            for (int i = 0; i < rawIndex; ++i) key(Qt::Key_Down);
            key(Qt::Key_Right);
            treeCopy.stage = 2; tick(); return;
        }
        case 2: {
            const auto observed = rows();
            int deepIndex = -1;
            for (int i = 0; i < observed.size(); ++i) {
                const auto row = observed[i].toObject();
                if (row["depth"].toInt() == 2 && row["uri"].toString().contains("%FF%0A/deep.txt")) {
                    deepIndex = i; treeCopy.sourceUri = row["uri"].toString();
                }
            }
            if (deepIndex < 0) { tick(); return; }
            static bool checkedLeft = false;
            if (!checkedLeft) {
                tree->forceActiveFocus();
                key(Qt::Key_Home);
                for (int i=1; i<deepIndex; ++i) key(Qt::Key_Down);
                const int before = tree->property("currentIndex").toInt();
                if (before < 1 || before >= observed.size() || !observed[before].toObject()["expanded"].toBool()) {
                    qWarning()<<"before Left"<<before<<deepIndex<<observed<<window->activeFocusItem();
                    fail(762, "expected expanded child before Left");return;
                }
                key(Qt::Key_Left);
                const auto collapsed = rows();
                if (collapsed.size() >= observed.size() || tree->property("currentIndex").toInt()!=before
                    || collapsed[before].toObject()["expanded"].toBool()
                    || collapsed[before].toObject()["uri"]!=observed[before].toObject()["uri"]) {
                    fail(763, "Left must collapse child in place");return;
                }
                checkedLeft = true;
                qInfo()<<"PASS tree Left collapses selected nested directory in place";
                key(Qt::Key_Right);tick();return;
            }
            QQuickItem* rowItem = nullptr;
            if (!QMetaObject::invokeMethod(tree, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, rowItem), Q_ARG(int, deepIndex))
                || !click(rowItem, Qt::LeftButton, true)) { tick(); return; }
            treeCopy.frozenSources = sources();
            const auto captured = QJsonDocument::fromJson(treeCopy.frozenSources.toUtf8()).array();
            if (captured.size() != 1 || captured[0].toObject()["uri"].toString() != treeCopy.sourceUri
                || !captured[0].toObject()["identity"].isObject()
                || captured[0].toObject()["identity"].toObject()["inode"].toString().isEmpty()) {
                fail(765, "real nested mouse selection has no codec identity"); return;
            }
            if (!readOriginal(treeCopy.original)) { fail(766, "cannot inspect raw-name fixture source"); return; }
            key(Qt::Key_C, Qt::ControlModifier);
            treeCopy.stage = 3; tick(); return;
        }
        case 3: {
            const auto* mime = QGuiApplication::clipboard()->mimeData();
            const auto encoded = treeCopy.sourceUri.toUtf8() + "\r\n";
            if (!mime || mime->data("text/uri-list") != encoded) { tick(); return; }
            if (mime->data("x-special/gnome-copied-files") != QByteArray("copy\n") + treeCopy.sourceUri.toUtf8()
                || mime->data("application/x-kde-cutselection") != "0") {
                fail(767, "nested clipboard has inconsistent copy protocols"); return;
            }
            treeCopy.grab = window->contentItem()->grabToImage();
            if (!treeCopy.grab) { fail(786, "cannot capture menu underlay"); return; }
            treeCopy.stage = 31; tick(); return;
        }
        case 31: {
            if (!treeCopy.grab || treeCopy.grab->image().isNull()) { tick(); return; }
            treeCopy.underlay = treeCopy.grab->image();
            if (!treeCopy.underlay.save(m_output + ".tree-menu-underlay.png")) { fail(787, "cannot save menu underlay"); return; }
            treeCopy.grab.clear();
            key(Qt::Key_Menu);
            treeCopy.stage = 4; tick(); return;
        }
        case 4: {
            auto* menu = root->findChild<QObject*>("treeContextMenu");
            if (!menu || !menu->property("opened").toBool()) { tick(); return; }
            if (menu->property("targetUri").toString() != treeCopy.sourceUri) { fail(768, "context target is not nested source"); return; }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_SQUARE") == 1) {
                auto* background = menu->property("background").value<QObject*>();
                auto* fallback = background ? background->findChild<QObject*>("menuRoundedFallback") : nullptr;
                if (!fallback || !fallback->property("visible").toBool()) { fail(792, "negative fixture requires software fallback"); return; }
                // Explicit negative fixture: reproduce the original square fill without
                // editing product sources or changing the corner acceptance test.
                fallback->setProperty("radius", 0);
            }
            treeCopy.grab = window->contentItem()->grabToImage();
            if (!treeCopy.grab) { fail(781, "cannot capture opened tree menu"); return; }
            treeCopy.stage = 40; tick(); return;
        }
        case 40: {
            if (!treeCopy.grab || treeCopy.grab->image().isNull()) { tick(); return; }
            if (!treeCopy.grab->saveToFile(m_output + ".tree-menu.png")) { fail(782, "cannot save opened tree menu"); return; }
            const QImage openedImage = treeCopy.grab->image();
            treeCopy.grab.clear();
            auto* menu = root->findChild<QObject*>("treeContextMenu");
            if (!menu || !menu->property("opened").toBool()) { fail(783, "menu closed before keyboard navigation"); return; }
            auto* background = qobject_cast<QQuickItem*>(menu->property("background").value<QObject*>());
            if (!background || treeCopy.underlay.size() != openedImage.size()) { fail(788, "menu pixel geometry unavailable"); return; }
            const bool shaderPath = m_engine.rootContext()->contextProperty("hicsBlobShaders").toBool();
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_GPU") == 1 && !shaderPath) { fail(793, "OpenGL probe did not enable the shader path"); return; }
            std::fprintf(stderr, "tree-copy menu renderer=%s\n", shaderPath ? "SDF" : "rounded-software");
            const auto plate = background->mapRectToScene(background->boundingRect());
            if (plate.width() < std::min(160.0, window->width() - 32.0)
                || plate.height() < 32 || !QRectF(0, 0, window->width(), window->height()).contains(plate)) {
                fail(789, "menu background has unreadable or clipped geometry"); return;
            }
            const double scaleX = double(openedImage.width()) / window->width();
            const double scaleY = double(openedImage.height()) / window->height();
            auto delta = [&](QPointF scene) {
                const int x = int(scene.x() * scaleX), y = int(scene.y() * scaleY);
                const auto before = treeCopy.underlay.pixelColor(x, y);
                const auto after = openedImage.pixelColor(x, y);
                return std::max({std::abs(before.red() - after.red()), std::abs(before.green() - after.green()), std::abs(before.blue() - after.blue())});
            };
            // Padding contains no menu text. These samples prove that a plate was
            // actually painted, so an entirely missing/transparent menu cannot pass.
            const int interior = std::max(delta(QPointF(plate.center().x(), plate.top() + 4)),
                delta(QPointF(plate.left() + 4, plate.center().y())));
            int cornerDelta = 0;
            for (int inset = 1; inset <= 3; ++inset) {
                for (const auto point : {QPointF(plate.left() + inset, plate.top() + inset),
                    QPointF(plate.right() - inset, plate.top() + inset),
                    QPointF(plate.left() + inset, plate.bottom() - inset),
                    QPointF(plate.right() - inset, plate.bottom() - inset)})
                    cornerDelta = std::max(cornerDelta, delta(point));
            }
            std::fprintf(stderr, "tree-copy menu pixels rect=%.1f,%.1f %.1fx%.1f interiorDelta=%d cornerDelta=%d\n",
                plate.x(), plate.y(), plate.width(), plate.height(), interior, cornerDelta);
            if (interior < 8) { fail(790, "menu interior is indistinguishable from underlay"); return; }
            // A soft shadow may alter the underlay slightly. An opaque square must
            // differ at least as much as the painted interior and is rejected.
            if (cornerDelta > std::max(8, interior / 3)) { fail(791, "menu paint spills into rounded corners"); return; }
            treeCopy.underlay = QImage();
            const int count = menu->property("count").toInt();
            QQuickItem* propertiesItem = nullptr;
            if (count <= 0 || !QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, propertiesItem), Q_ARG(int, count - 1))
                || !propertiesItem || !propertiesItem->isEnabled()) { fail(784, "last Properties menu action unavailable"); return; }
            // Qt Menu supports Down navigation; Home/End are not assumed. Separators
            // are skipped by the real menu, and the loop is bounded even if focus fails.
            for (int attempts = 0; attempts <= count && menu->property("currentIndex").toInt() != count - 1; ++attempts)
                key(Qt::Key_Down);
            std::fprintf(stderr, "tree-copy context Down currentIndex=%d count=%d width=%.1f focus=%s\n",
                menu->property("currentIndex").toInt(), count, menu->property("width").toDouble(),
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "<none>");
            if (menu->property("currentIndex").toInt() != count - 1) { fail(785, "real Down navigation cannot reach Properties"); return; }
            key(Qt::Key_Return);
            treeCopy.stage = 5; tick(); return;
        }
        case 5: {
            auto* properties = root->findChild<QObject*>("propertiesDialog");
            auto* metadata = root->findChild<QObject*>("propertiesModel");
            if (!properties || !metadata || !properties->property("opened").toBool() || metadata->property("busy").toBool()) {
                if (treeCopy.deadline.elapsed() >= treeCopy.nextDiagnostic) {
                    auto* menu = root->findChild<QObject*>("treeContextMenu");
                    qWarning() << "tree-copy waiting Properties"
                        << "dialog" << properties << "visible" << (properties ? properties->property("visible") : QVariant())
                        << "opened" << (properties ? properties->property("opened") : QVariant())
                        << "metadata" << metadata << "busy" << (metadata ? metadata->property("busy") : QVariant())
                        << "requestedUri" << (metadata ? metadata->property("requestedUri") : QVariant())
                        << "menuVisible" << (menu ? menu->property("visible") : QVariant())
                        << "menuIndex" << (menu ? menu->property("currentIndex") : QVariant())
                        << "focus" << window->activeFocusItem();
                    treeCopy.nextDiagnostic = treeCopy.deadline.elapsed() + 1000;
                }
                tick(); return;
            }
            if (metadata->property("requestedUri").toString() != treeCopy.sourceUri
                || !metadata->property("error").toString().isEmpty()) { fail(769, "nested context properties inspected wrong object"); return; }
            key(Qt::Key_Escape);
            treeCopy.stage = 6; tick(); return;
        }
        case 6: {
            auto* properties = root->findChild<QObject*>("propertiesDialog");
            if (properties && properties->property("visible").toBool()) { tick(); return; }
            auto* copy = root->findChild<QQuickItem*>("copyToButton");
            if (!copy || !copy->isEnabled() || !click(copy)) { fail(770, "nested selection cannot reach Copy toolbar"); return; }
            treeCopy.stage = 7; tick(); return;
        }
        case 7: {
            if (!dialog->property("opened").toBool()) { tick(); return; }
            if (dialog->property("sourcesJson").toString() != treeCopy.frozenSources
                || job->property("busy").toBool() || job->property("hasReport").toBool()) {
                fail(771, "Copy dialog did not capture immutable selection"); return;
            }
            if (!click(root->findChild<QQuickItem*>("copyCancel"))) { tick(); return; }
            treeCopy.stage = 8; tick(); return;
        }
        case 8: {
            if (dialog->property("visible").toBool()) { tick(); return; }
            if (job->property("busy").toBool() || job->property("hasReport").toBool() || QFileInfo::exists(copiedPath)) {
                fail(772, "cancel admitted a copy job"); return;
            }
            if (!click(root->findChild<QQuickItem*>("copyToButton"))) { fail(773, "Copy toolbar cannot reopen"); return; }
            treeCopy.stage = 9; tick(); return;
        }
        case 9: {
            if (!dialog->property("opened").toBool()) { tick(); return; }
            if (dialog->property("sourcesJson").toString() != treeCopy.frozenSources) { fail(774, "reopened copy changed selected inode"); return; }
            if (!QMetaObject::invokeMethod(destination, "openDirectory", Q_ARG(QString, target))) { fail(775, "destination navigation API missing"); return; }
            treeCopy.stage = 10; tick(); return;
        }
        case 10: {
            if (destination->property("busy").toBool() || destination->property("location").toString() != target) { tick(); return; }
            if (!destination->property("error").toString().isEmpty()) { fail(776, "destination could not load"); return; }
            if (!click(root->findChild<QQuickItem*>("copyStart"))) { tick(); return; }
            treeCopy.stage = 11; tick(); return;
        }
        case 11: {
            if (job->property("busy").toBool() || !job->property("hasReport").toBool()) { tick(); return; }
            const auto report = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            if (report["phase"].toInt() != 3 || report["copied"].toInt() != 1 || report["failed"].toInt() != 0) {
                fail(777, "real nested copy did not complete successfully"); return;
            }
            QByteArray original;
            QFile copied(copiedPath);
            if (!readOriginal(original) || !copied.open(QIODevice::ReadOnly)
                || original != treeCopy.original || copied.readAll() != treeCopy.original) {
                fail(778, "copy bytes differ or original changed"); return;
            }
            treeCopy.grab = window->contentItem()->grabToImage();
            if (!treeCopy.grab) { fail(779, "could not grab completion UI"); return; }
            treeCopy.stage = 12; tick(); return;
        }
        default: {
            if (!treeCopy.grab || treeCopy.grab->image().isNull()) { tick(); return; }
            if (!treeCopy.grab->saveToFile(m_output + ".tree-copy.png")) { fail(780, "cannot save completion screenshot"); return; }
            treeCopy.grab.clear(); m_treeCopyDone = true;
            std::fprintf(stderr, "PASS: real nested Tree selection, identity snapshot, URI clipboard, context Properties, Copy cancel and real copied bytes\n");
            tick(); return;
        }
        }
    }
}
