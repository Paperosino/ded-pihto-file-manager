if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILTER_RETAIN") == 1) {
    static int stage = 0;
    static int initialTotal = 0;
    static bool dispatching = false;
    static QString both, onlyB;
    static QElapsedTimer lifetime;
    static quint64 frameSerial = 0, barrierSerial = 0;
    static int barrierStage = -1;
    static bool observingFrames = false;
    static bool observingRefresh = false;
    if (!observingRefresh) {
        observingRefresh = true;
        connect(qobject_cast<QAbstractItemModel*>(model), &QAbstractItemModel::modelReset, this, [] {
            qCritical("unexpected modelReset in filter workflow");
            finishSmoke(882);
        });
        // F5 only removes a hidden file in this fixture. Even a transient
        // insertion would expose an unfiltered row to synchronous consumers.
        connect(qobject_cast<QAbstractItemModel*>(model), &QAbstractItemModel::rowsInserted, this, [] {
            if (stage == 9) {
                qCritical("refresh temporarily exposed a nonmatching row");
                finishSmoke(882);
            }
        });
        connect(model, SIGNAL(refreshApplied()), this, SLOT(watch_applied()));
    }
    if (!observingFrames) {
        observingFrames = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frameSerial; }, Qt::QueuedConnection);
    }
    if (!lifetime.isValid()) lifetime.start();
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* why) {
        auto* failedView = root->findChild<QQuickItem*>("folderView");
        std::fprintf(stderr, "filter-retain stage=%d: %s\n", stage, why);
        qWarning() << "filter-retain model state" << model->property("count") << model->property("totalCount")
            << model->property("selectedCount") << model->property("busy") << model->property("refreshing")
            << model->property("sorting") << model->property("creatingDirectory")
            << model->property("error") << model->property("watchError") << model->property("location")
            << "refresh applied/expected" << m_watchApplied << m_watchExpected
            << "editing" << (failedView ? failedView->property("newFolderEditing") : QVariant())
            << "focus" << (window->activeFocusItem() ? window->activeFocusItem()->objectName() : QString());
        stage = -1;
        finishSmoke(893);
    };
    if (stage == -1) return;
    if (stage == 12) { finishSmoke(0); return; }
    if (lifetime.elapsed() > 20000) { fail("timeout"); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* bar = root->findChild<QObject*>("filterBar");
    auto* needle = bar ? bar->findChild<QQuickItem*>("filterNeedle") : nullptr;
    if (!view || !bar || !needle) { fail("missing real filter UI"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("sorting").toBool() || model->property("refreshing").toBool()) return;
    auto findRow = [&](QQuickItem*, const QString& suffix) -> QQuickItem* {
            auto* viewport = root->findChild<QQuickItem*>("listViewport");
            if (!viewport) return nullptr;
            for (int index = 0; index < model->property("count").toInt(); ++index) {
                QString uri;
                if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, index))) return nullptr;
                if (!uri.endsWith(suffix)) continue;
                QQuickItem* row = nullptr;
                if (!QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index))) return nullptr;
                return row && row->property("entryUri").toString() == uri ? row : nullptr;
            }
            return nullptr;
        };
    auto pointer = [&](QQuickItem* item, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto point = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        static ulong stamp = 800000;
        stamp += 1000;
        for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, modifiers);
            event.setTimestamp(stamp++);
            QCoreApplication::sendEvent(window, &event);
        }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto snapshotIs = [&](const QString& expected) {
        QString actual;
        return QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, actual))
            && QJsonDocument::fromJson(actual.toUtf8()) == QJsonDocument::fromJson(expected.toUtf8());
    };
    auto typeFilter = [&] {
        for (const auto character : QStringLiteral("file10"))
            key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
    };
    auto frameReady = [&] {
        if (barrierStage != stage) {
            barrierStage = stage; barrierSerial = frameSerial; window->update(); return false;
        }
        if (frameSerial <= barrierSerial) { window->update(); return false; }
        return true;
    };
    if (stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
            || !QFile::exists(QDir::homePath() + "/../filter-retention-fixture")) {
            fail("not an owned fixture"); return;
        }
        if (model->property("count").toInt() != 3) return;
        // The shared fixture also contains .private: totalCount includes hidden entries.
        initialTotal = QDir(QDir::homePath()).entryList(QDir::AllEntries | QDir::Hidden | QDir::NoDotAndDotDot).size();
        if (model->property("totalCount").toInt() != initialTotal) { fail("initial filesystem total differs"); return; }
        auto* a = findRow(view, "/file2.txt");
        auto* b = findRow(view, "/file10.txt");
        if (!a || !b) return;
        stage = 1;
        if (!pointer(a) || !pointer(b, Qt::ControlModifier)) fail("cannot select real file rows");
        return;
    }
    if (stage == 1) {
        if (model->property("selectedCount").toInt() != 2
            || !QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, both))) {
            fail("initial pointer selection differs"); return;
        }
        QJsonArray b;
        for (const auto source : QJsonDocument::fromJson(both.toUtf8()).array())
            if (source.toObject().value("uri").toString().endsWith("/file10.txt")) b.append(source);
        if (b.size() != 1) { fail("missing B identity"); return; }
        onlyB = QString::fromUtf8(QJsonDocument(b).toJson(QJsonDocument::Compact));
        stage = 2; key(Qt::Key_F, Qt::ControlModifier); return;
    }
    if (stage == 2 || stage == 7) {
        if (!bar->property("visibleBar").toBool() || !needle->hasActiveFocus()) return;
        if (!needle->property("text").toString().isEmpty()) { fail("filter needle was not cleared"); return; }
        stage = stage == 2 ? 3 : 8;
        typeFilter(); return;
    }
    if (stage == 3) {
        if (model->property("count").toInt() != 1) return;
        if (!frameReady()) return;
        if (model->property("selectedCount").toInt() != 1 || !snapshotIs(onlyB)) {
            fail("filtered command snapshot must contain only visible B"); return;
        }
        auto* row = findRow(view, "/file10.txt");
        if (!row || !row->property("isSelected").toBool()) { fail("filtered visible row is not selected"); return; }
        stage = 4;
        if (!pointer(root->findChild<QQuickItem*>("renameButton"))) fail("visible-only Rename is unavailable");
        return;
    }
    if (stage == 4) {
        auto* editor = root->findChild<QQuickItem*>("newFolderName");
        if (!view->property("newFolderEditing").toBool() || !editor || !editor->hasActiveFocus()) return;
        if (!view->property("renamingEntry").toBool() || model->property("renameName").toString() != "file10.txt") {
            fail("Rename did not target visible B"); return;
        }
        stage = 5; key(Qt::Key_Escape); return;
    }
    if (stage == 5) {
        if (view->property("newFolderEditing").toBool()) return;
        stage = 6;
        key(Qt::Key_F, Qt::ControlModifier);
        key(Qt::Key_Escape); return;
    }
    if (stage == 6) {
        if (model->property("count").toInt() != 3) return;
        if (!frameReady()) return;
        auto* a = findRow(view, "/file2.txt");
        auto* b = findRow(view, "/file10.txt");
        if (!a || !b) { window->update(); return; }
        if (model->property("selectedCount").toInt() != 2 || !snapshotIs(both)
            || !a || !b || !a->property("isSelected").toBool() || !b->property("isSelected").toBool()) {
            QString actual;
            QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, actual));
            qWarning() << "filter-retain selected sources" << both << actual
                << "actual A" << a << a->property("index") << a->property("isSelected")
                << "actual B" << b << b->property("index") << b->property("isSelected");
            if (auto* projection = qobject_cast<QAbstractItemModel*>(model)) {
                const int role = projection->roleNames().key(QByteArrayLiteral("isSelected"), -1);
                for (int index = 0; index < projection->rowCount(); ++index)
                    qWarning() << "filter-retain cache role" << index << projection->data(projection->index(index, 0), role);
            }
            fail("clearing filter lost retained identity or selected role"); return;
        }
        stage = 7; key(Qt::Key_F, Qt::ControlModifier); return;
    }
    if (stage == 8) {
        if (model->property("count").toInt() != 1) return;
        stage = 9;
        m_watchExpected = m_watchApplied + 1;
        if (!QFile::remove(QDir::homePath() + "/file2.txt")) { fail("owned fixture deletion failed"); return; }
        key(Qt::Key_F5);
        qWarning() << "filter-retain immediately after F5" << model->property("refreshing")
            << model->property("creatingDirectory") << view->property("newFolderEditing")
            << (window->activeFocusItem() ? window->activeFocusItem()->objectName() : QString());
        return;
    }
    if (stage == 9) {
        if (m_watchApplied < m_watchExpected || model->property("totalCount").toInt() != initialTotal - 1) return;
        if (!frameReady()) return;
        if (model->property("count").toInt() != 1 || model->property("selectedCount").toInt() != 1 || !snapshotIs(onlyB)) {
            fail("refresh discarded active filter or visible-only selection"); return;
        }
        stage = 10;
        key(Qt::Key_F, Qt::ControlModifier); key(Qt::Key_Escape); return;
    }
    if (stage == 10) {
        if (model->property("count").toInt() != 2) return;
        if (!frameReady()) return;
        if (model->property("selectedCount").toInt() != 1 || !snapshotIs(onlyB)) { fail("refresh did not prune deleted hidden A"); return; }
        key(Qt::Key_Escape);
        stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("capture failed"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(894); return; }
            std::fprintf(stderr, "PASS: filter retains hidden selection, visible-only snapshot/Rename, clear restores roles, refresh preserves filter and prunes deleted hidden source\n");
            stage = 12; check();
        });
        return;
    }
}
