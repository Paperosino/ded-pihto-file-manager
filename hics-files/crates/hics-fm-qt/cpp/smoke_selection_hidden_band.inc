// Include before the ordinary ready gate: this probe owns its deadline and frame barrier.
// Selection changes and ordinary filtering use real window pointer/key event routing.
// The final case explicitly labels one controlled structural concurrency injection.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_HIDDEN_BAND") == 1) {
    static int stage = 0, gesture = 0, barrierStage = -1, barrierGesture = -1;
    static bool dispatching = false, framesConnected = false;
    static QElapsedTimer deadline;
    static quint64 frame = 0, barrier = 0;
    static ulong timestamp = 960000;
    static QString sourceA, sourceB, beforeFilterClose;
    static QPointF from, to;
    if (!deadline.isValid()) deadline.start();
    if (!framesConnected) {
        framesConnected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++frame; }, Qt::QueuedConnection);
    }
    if (dispatching) return;
    QScopedValueRollback<bool> guard(dispatching, true);
    QTimer::singleShot(32, this, &SmokeProbe::check);
    auto fail = [&](const char* reason) {
        std::fprintf(stderr, "selection-hidden-band stage=%d gesture=%d: %s\n", stage, gesture, reason);
        stage = -1; QCoreApplication::exit(890);
    };
    if (stage == -1) return;
    if (deadline.elapsed() > 30000) { fail("deadline waiting for connected hidden band/capture"); return; }
    if (stage == 30) return;
    if (!QDir::homePath().startsWith("/var/tmp/dpfm/")
        || !QFile::exists(QDir::homePath() + "/../selection-context-fixture")) {
        fail("not an owned selection-context fixture"); return;
    }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* filter = root->findChild<QObject*>("filterBar");
    auto* needle = filter ? filter->findChild<QQuickItem*>("filterNeedle") : nullptr;
    auto* band = root->findChild<QQuickItem*>("rubberBand");
    if (!view || !needle || !band) { fail("missing connected controls"); return; }
    if (!root->property("fontsReady").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || model->property("sorting").toBool()
        || view->property("switching").toBool()) return;
    if (view->property("mode").toString() != "list") { fail("fixture must remain in List"); return; }
    auto readyFrame = [&] {
        if (barrierStage != stage || barrierGesture != gesture) {
            barrierStage = stage; barrierGesture = gesture; barrier = frame; window->update(); return false;
        }
        if (frame <= barrier) { window->update(); return false; }
        return true;
    };
    auto object = [](QVariant value) -> QObject* {
        if (auto* result = value.value<QObject*>()) return result;
        return value.canConvert<QJSValue>() ? value.value<QJSValue>().toQObject() : nullptr;
    };
    auto* loader = view->findChild<QObject*>("activeViewLoader");
    auto* projection = loader ? object(loader->property("item")) : nullptr;
    auto* viewport = projection ? object(projection->property("viewport")) : nullptr;
    auto rowAt = [&](int index) -> QQuickItem* {
        QQuickItem* row = nullptr;
        if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex",
            Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, index));
        return row && row->property("index").toInt() == index ? row : nullptr;
    };
    auto rowUri = [](QQuickItem* row) {
        if (!row) return QString();
        if (row->property("entryUri").isValid()) return row->property("entryUri").toString();
        const auto data = row->property("modelData");
        return data.canConvert<QJSValue>() ? data.value<QJSValue>().property("uri").toString()
            : data.toMap().value("uri").toString();
    };
    auto findRow = [&](const QString& suffix) -> QQuickItem* {
        if (viewport) for (int index = 0; index < viewport->property("count").toInt(); ++index) {
            auto* row = rowAt(index);
            if (rowUri(row).endsWith(suffix)) return row;
        }
        return nullptr;
    };
    auto selected = [](QQuickItem* row) {
        return row && (row->property("isSelected").isValid()
            ? row->property("isSelected").toBool() : row->property("selected").toBool());
    };
    auto counts = [&](int visible, int retained) {
        return view->property("selectionCount").toInt() == visible
            && view->property("retainedSelectionCount").isValid()
            && view->property("retainedSelectionCount").toInt() == retained;
    };
    auto sources = [&] {
        QVariant result;
        QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, result));
        return result.toString();
    };
    auto same = [](const QString& a, const QString& b) {
        const auto left = QJsonDocument::fromJson(a.toUtf8());
        const auto right = QJsonDocument::fromJson(b.toUtf8());
        return left.isArray() && right.isArray() && left == right;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    const Qt::KeyboardModifiers modifiers = (gesture == 1 || gesture == 3) ? Qt::ControlModifier
        : gesture == 2 ? Qt::ShiftModifier : Qt::NoModifier;
    auto pointer = [&](QEvent::Type type, const QPointF& point, Qt::KeyboardModifiers mods, bool held) {
        QMouseEvent event(type, point, point, type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
            held ? Qt::LeftButton : Qt::NoButton, mods);
        event.setTimestamp(timestamp++); QCoreApplication::sendEvent(window, &event);
    };
    auto click = [&](QQuickItem* row) {
        if (!row || !row->isVisible() || !row->isEnabled()) return false;
        const auto point = row->mapToScene(QPointF(row->width()/2, row->height()/2));
        if (!QRectF(0, 0, window->width(), window->height()).contains(point)) return false;
        timestamp += 1000; // Keep successive physical clicks outside double-click detection.
        pointer(QEvent::MouseMove, point, Qt::NoModifier, false);
        pointer(QEvent::MouseButtonPress, point, Qt::NoModifier, true);
        pointer(QEvent::MouseButtonRelease, point, Qt::NoModifier, false);
        return true;
    };
    if (!readyFrame()) return;
    if (stage == 0) {
        if (model->property("count").toInt() != 3 || !findRow("/file2.txt")) return;
        stage = 1; if (!click(findRow("/file2.txt"))) fail("cannot physically select A"); return;
    }
    if (stage == 1) {
        if (!counts(1, 1) || !selected(findRow("/file2.txt"))) { fail("click A selection differs"); return; }
        const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
        if (actual.size() != 1 || !actual[0].toObject().value("uri").toString().endsWith("/file2.txt")) {
            fail("A receipt is missing"); return;
        }
        if (sourceA.isEmpty()) sourceA = sources();
        else if (!same(sourceA, sources())) { fail("A frozen receipt changed"); return; }
        stage = 2; key(Qt::Key_F, Qt::ControlModifier); return;
    }
    if (stage == 2) {
        if (!needle->hasActiveFocus()) return;
        stage = 3;
        for (const auto character : QStringLiteral("file10"))
            key(character.toUpper().unicode(), Qt::NoModifier, QString(character));
        return;
    }
    if (stage == 3) {
        if (model->property("count").toInt() != 1 || !findRow("/file10.txt")) return;
        if (!counts(0, 1) || sources() != "[]" || selected(findRow("/file10.txt"))) {
            fail("filter forgot hidden A or exposed it as an operation target"); return;
        }
        auto* row = findRow("/file10.txt");
        auto* areaItem = qobject_cast<QQuickItem*>(viewport);
        if (!areaItem) { fail("missing live viewport"); return; }
        const auto rect = row->mapRectToScene(row->boundingRect());
        const auto area = areaItem->mapRectToScene(areaItem->boundingRect());
        const qreal top = rect.bottom() + 6, bottom = area.bottom() - 6;
        if (rect.isEmpty() || bottom <= top || !view->property("bandAvailable").toBool()) {
            fail("fixture has no empty background for the band"); return;
        }
        from = QPointF(area.left() + area.width() * 0.9, top + (bottom - top) * 0.5);
        to = QPointF(rect.left() + 8, rect.bottom() - rect.height()/4);
        const auto hit = QRectF(from, to).normalized();
        if (!area.contains(from) || !hit.intersects(rect) || hit.contains(rect.center())
            || !QRectF(0, 0, window->width(), window->height()).contains(from)) {
            fail("fixture geometry does not isolate a partial B hit"); return;
        }
        stage = 4; pointer(QEvent::MouseButtonPress, from, modifiers, true); return;
    }
    if (stage == 4) {
        stage = 5; pointer(QEvent::MouseMove, QPointF(from.x(), (from.y()+to.y())/2), modifiers, true); return;
    }
    if (stage == 5) {
        stage = 6; pointer(QEvent::MouseMove, to, modifiers, true); return;
    }
    if (stage == 6) {
        if (!view->property("bandActive").toBool() || !band->isVisible()) { fail("physical drag has no band"); return; }
        if (gesture == 1 || gesture == 3) {
            if (!counts(0, 1) || sources() != "[]" || selected(findRow("/file10.txt"))) {
                fail("Ctrl band changed selection before release"); return;
            }
        } else {
            if (!counts(1, gesture == 2 ? 2 : 1) || !selected(findRow("/file10.txt"))) {
                fail("live plain/Shift band selection differs"); return;
            }
            const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
            if (actual.size() != 1 || !actual[0].toObject().value("uri").toString().endsWith("/file10.txt")) {
                fail("live B operation receipt differs"); return;
            }
            if (sourceB.isEmpty()) sourceB = sources();
            else if (!same(sourceB, sources())) { fail("live B frozen receipt changed"); return; }
        }
        if (gesture == 3) {
            // Controlled concurrency injection while a real Ctrl drag owns the press.
            // This proves structural cancellation, not pointer access through an active grab.
            stage = 20;
            if (!QMetaObject::invokeMethod(model, "clearFilter")) fail("controlled clearFilter unavailable");
            return;
        }
        stage = 7;
        if (gesture == 0) key(Qt::Key_Escape);
        else pointer(QEvent::MouseButtonRelease, to, modifiers, false);
        return;
    }
    if (stage == 7 && gesture == 0) {
        if (view->property("bandActive").toBool() || band->isVisible()
            || !counts(0, 1) || sources() != "[]") { fail("Escape failed to restore hidden A before release"); return; }
        stage = 8; pointer(QEvent::MouseButtonRelease, to, modifiers, false); return;
    }
    if (stage == 20) {
        if (model->property("count").toInt() != 3 || !findRow("/file2.txt") || !findRow("/file10.txt")) return;
        if (view->property("bandActive").toBool() || band->isVisible() || !counts(1, 1)
            || !same(sourceA, sources()) || !selected(findRow("/file2.txt"))
            || selected(findRow("/file10.txt"))) {
            fail("structural projection change did not cancel pending Ctrl band and restore A"); return;
        }
        stage = 8; pointer(QEvent::MouseButtonRelease, to, modifiers, false); return;
    }
    if (stage == 7 || stage == 8) {
        if (view->property("bandActive").toBool() || band->isVisible()) { fail("release left a visible band"); return; }
        if (gesture == 3) {
            if (!counts(1, 1) || !same(sourceA, sources()) || !selected(findRow("/file2.txt"))
                || selected(findRow("/file10.txt"))) {
                fail("late release committed stale B after structural cancellation"); return;
            }
        } else if (gesture == 0) {
            if (!counts(0, 1) || sources() != "[]" || selected(findRow("/file10.txt"))) {
                fail("late release recommitted cancelled B"); return;
            }
        } else if (!counts(1, 2) || !selected(findRow("/file10.txt")) || !same(sourceB, sources())) {
            fail("additive release lost hidden A or changed visible-only B receipt"); return;
        }
        stage = 9; key(Qt::Key_F, Qt::ControlModifier); return;
    }
    if (stage == 9) {
        if (!needle->hasActiveFocus()) return;
        stage = 10; key(Qt::Key_Escape); return;
    }
    if (stage == 10) {
        if (model->property("count").toInt() != 3 || !findRow("/file2.txt") || !findRow("/file10.txt")) return;
        const auto expectedA = QJsonDocument::fromJson(sourceA.toUtf8()).array();
        const auto expectedB = QJsonDocument::fromJson(sourceB.toUtf8()).array();
        const auto actual = QJsonDocument::fromJson(sources().toUtf8()).array();
        const bool additive = gesture == 1 || gesture == 2;
        if (!counts(additive ? 2 : 1, additive ? 2 : 1)
            || !selected(findRow("/file2.txt")) || selected(findRow("/file10.txt")) != additive
            || actual.size() != (additive ? 2 : 1) || !actual.contains(expectedA[0])
            || (additive && !actual.contains(expectedB[0]))) {
            fail("clearing filter failed to restore exact frozen A/B receipts and live delegates"); return;
        }
        beforeFilterClose = sources();
        stage = 11;
        // A controlled backend clear now synchronises the field immediately:
        // its first Escape already closed the empty bar. Never send another
        // Escape into the view and silently clear the restored selection.
        if (filter->property("visibleBar").toBool()) key(Qt::Key_Escape);
        return;
    }
    if (stage == 11) {
        if (filter->property("visibleBar").toBool() || !view->hasActiveFocus()) return;
        const bool additive = gesture == 1 || gesture == 2;
        if (!counts(additive ? 2 : 1, additive ? 2 : 1) || !same(beforeFilterClose, sources())) {
            fail("closing filter changed restored band selection"); return;
        }
        if (++gesture < 4) { stage = 0; return; }
        stage = 30;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("final capture unavailable"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT"));
            m_copyJobGrab.clear();
            stage = -1;
            if (!saved) { QCoreApplication::exit(891); return; }
            std::fprintf(stderr, "PASS: connected hidden A band B Escape and late release rollback; Ctrl/Shift preserve hidden A; visible-only B targets; filter restores exact frozen receipts; controlled structural cancellation rejects stale release\n");
            QCoreApplication::exit(0);
        });
        return;
    }
    return;
}
