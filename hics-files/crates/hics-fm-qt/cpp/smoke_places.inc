// Controlled input into the actual application root; disk oracle belongs to Python.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_PLACES")) {
    struct PlacesProbe {
        int resets = 0, stage = 0, barrierStage = -1, focusWait = 0;
        quint64 frames = 0, barrier = 0;
        bool connected = false, dispatching = false, altRenameTested = false;
        bool modalDrawerVisible = false, modalPlacesVisible = false;
        QPointF dragStart, dragEnd;
        int wheels = 0;
        ulong timestamp = 2900000;
        QElapsedTimer deadline;
    };
    static PlacesProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frames; }, Qt::QueuedConnection);
    }
    if (p.stage < 0) return;
    QTimer::singleShot(25, this, &SmokeProbe::check);
    if (p.dispatching) return;
    QScopedValueRollback<bool> guard(p.dispatching, true);
    auto fail = [&](const char* text) {
        std::fprintf(stderr, "places stage=%d: %s\n", p.stage, text);
        p.stage = -1;
        if (window->contentItem()->size().isEmpty()) { finishSmoke(892); return; }
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { finishSmoke(892); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".failure.png");
            std::fprintf(stderr, "places failure screenshot saved=%d\n", saved);
            m_copyJobGrab.clear(); finishSmoke(892);
        });
        QTimer::singleShot(1000, this, [] { finishSmoke(892); });
    };
    if (p.deadline.elapsed() > 14000) { fail("deadline"); return; }
    const QString phase = qEnvironmentVariable("HICS_FM_SMOKE_PLACES");
    auto* places = root->findChild<QObject*>("placesModel");
    const bool narrow = root->property("narrowPlaces").toBool();
    auto* sidebar = root->findChild<QQuickItem*>(narrow ? "narrowPlacesSidebar" : "widePlacesSidebar");
    auto* drawer = root->findChild<QObject*>("placesDrawer");
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* list = sidebar ? sidebar->findChild<QQuickItem*>("placesList") : nullptr;
    auto* editor = sidebar ? sidebar->findChild<QObject*>("bookmarkEditor") : nullptr;
    auto* name = editor ? editor->findChild<QQuickItem*>("bookmarkName") : nullptr;
    auto* save = editor ? editor->findChild<QQuickItem*>("bookmarkSave") : nullptr;
    if (!places || !sidebar || !drawer || !view || !list || !editor || !name || !save) { fail("missing product object"); return; }
    auto ready = [&] { return places->property("ready").toBool() && !places->property("busy").toBool() && !model->property("busy").toBool() && root->property("fontsReady").toBool(); };
    auto entries = [&] { return QJsonDocument::fromJson(places->property("entries").toString().toUtf8()).array(); };
    auto entry = [&](const QString& id) {
        for (const auto& value : entries()) if (value.toObject().value("id").toString() == id) return value.toObject();
        return QJsonObject();
    };
    auto rowIndex = [&](const QString& id) {
        QVariant result;
        if (!QMetaObject::invokeMethod(sidebar,"positionOf",Q_RETURN_ARG(QVariant,result),Q_ARG(QVariant,QVariant(id)))) return -1;
        return result.toInt();
    };
    auto focusEntry = [&](const QString& id) {
        const auto i = rowIndex(id);
        if (i < 0) return false;
        list->setProperty("currentIndex", i); list->forceActiveFocus(); return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto togglePlacesKey = [&] {
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) key(Qt::Key_P, Qt::ControlModifier | Qt::AltModifier);
        else key(Qt::Key_F9);
    };
    // ListView delegates have visual parents that need not be QObject parents.
    auto visualChild = [](QQuickItem* parent, const QString& objectName) -> QQuickItem* {
        QList<QQuickItem*> pending;
        if (parent) pending.append(parent);
        for (int visited = 0; !pending.isEmpty() && visited < 4096; ++visited) {
            auto* item = pending.takeLast();
            if (item->objectName() == objectName) return item;
            for (auto* child : item->childItems()) if (pending.size() < 4096) pending.append(child);
        }
        return nullptr;
    };
    auto pointer = [&](QQuickItem* target) {
        if (!target || !target->isVisible() || !target->isEnabled() || target->window() != window) {
            std::fprintf(stderr, "places pointer invalid target=%s visible=%d enabled=%d\n", target ? qPrintable(target->objectName()) : "<missing>", target && target->isVisible(), target && target->isEnabled());
            return false;
        }
        const auto point = target->mapToScene(QPointF(target->width()/2, target->height()/2));
        bool clipped = !window->contentItem()->contains(window->contentItem()->mapFromScene(point));
        for (auto* ancestor = target->parentItem(); ancestor; ancestor = ancestor->parentItem())
            if (ancestor->clip() && !ancestor->contains(ancestor->mapFromScene(point))) clipped = true;
        auto* hit = window->contentItem();
        for (int depth = 0; depth < 128; ++depth) {
            auto* child = hit->childAt(hit->mapFromScene(point).x(), hit->mapFromScene(point).y());
            if (!child) break;
            hit = child;
        }
        if (clipped) {
            std::fprintf(stderr, "places pointer clipped target=%s point=%.1f,%.1f hit=%s down=0\n", qPrintable(target->objectName()), point.x(), point.y(), qPrintable(hit->objectName()));
            return false;
        }
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(++p.timestamp); press.setTimestamp(++p.timestamp); release.setTimestamp(++p.timestamp);
        QCoreApplication::sendEvent(target->window(), &move); QCoreApplication::sendEvent(target->window(), &press);
        const bool delivered = target->property("down").toBool();
        QCoreApplication::sendEvent(target->window(), &release);
        if (!delivered) std::fprintf(stderr, "places pointer rejected target=%s point=%.1f,%.1f size=%.1f,%.1f hit=%s(%s) down=%d\n", qPrintable(target->objectName()), point.x(), point.y(), target->width(), target->height(), qPrintable(hit->objectName()), hit->metaObject()->className(), delivered);
        return delivered;
    };
    auto frameReady = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frames; window->update(); return false; }
        if (p.frames <= p.barrier) { window->update(); return false; }
        return true;
    };
    if (phase.startsWith("sections-") && p.stage != 30) {
        if (!ready() || !frameReady()) return;
        if (p.stage==0) {
            if (narrow) togglePlacesKey();
            ++p.stage; return;
        }
        const bool revealed=phase=="sections-tag-read" && p.stage==3;
        if (narrow && !revealed && !drawer->property("opened").toBool()) return;
        if (narrow && revealed && drawer->property("visible").toBool()) return;
        auto *field=sidebar->findChild<QQuickItem*>("placesSearch");
        if (!field) {fail("missing place filter");return;}
        const int mask=places->property("collapsed").toInt();
        if (phase=="sections-invalid") {
            if (!places->property("sectionError").toBool() || rowIndex("root")<0) {fail("invalid settings lost destinations");return;}
            p.stage=30;return;
        }
        if (places->property("sectionError").toBool()) {fail("unexpected section error");return;}
        if (phase.startsWith("sections-tag")) {
            if(p.stage==1 && phase=="sections-tags") {
                if(mask!=7 || !pointer(visualChild(list,"place-section/tags"))) {fail("open folder tags");return;}
                ++p.stage;return;
            }
            if(mask!=15) {fail("tag persistence");return;}
            if(!revealed && places->property("tagSnapshot").toString().isEmpty()) return;
            if(!revealed && (rowIndex("tag/project")<0 || rowIndex("tag/work")<0)) {fail("missing tags");return;}
            if(phase=="sections-tags") {p.stage=30;return;}
            if(p.stage==1) {
                auto* group=visualChild(list,"place-tag/project");
                auto *work=visualChild(list,"place-tag/work");
                if(!work || work->property("text").toString()!="Work (1)" || !group || group->property("text").toString()!="Project (2)" || !focusEntry("tag/work")) {fail("tag count");return;}
                key(Qt::Key_Return);++p.stage;return;
            }
            if(p.stage==2) {
                key(Qt::Key_Down);key(Qt::Key_Return);++p.stage;return;
            }
            QVariant selected;
            QMetaObject::invokeMethod(view,"selectionSourcesJson",Q_RETURN_ARG(QVariant,selected));
            const auto items=QJsonDocument::fromJson(selected.toString().toUtf8()).array();
            if(items.isEmpty()) return;
            if(items.size()!=1 || items.first().toObject()["uri"].toString()!=QUrl::fromLocalFile(QDir::homePath()+"/untouched.txt").toString()) {fail("wrong tag hit");return;}
            p.stage=30;return;
        }
        switch(p.stage) {
        case 1:
            if (phase=="sections-read") {
                if (mask!=7 || list->property("count").toInt()!=4 || rowIndex("root")>=0) {fail("collapsed restart");return;}
                if(!focusEntry("section/places")) {fail("no locations");return;}
                key(Qt::Key_Right); p.stage=8;return;
            }
            if (mask || !pointer(visualChild(list,"place-section/recent"))) {fail("recent toggle");return;}
            break;
        case 2:
            if(mask!=4 || rowIndex("recent/action")>=0 || !focusEntry("root")) {fail("recent or home");return;}
            key(Qt::Key_Left);break;
        case 3:
            if(list->property("currentIndex").toInt()!=rowIndex("section/places")) {fail("left to heading");return;}
            key(Qt::Key_Left);break;
        case 4:
            if(mask!=5 || rowIndex("root")>=0 || rowIndex("home")<0 || !focusEntry("section/bookmarks")) {fail("locations");return;}
            key(Qt::Key_Space);break;
        case 5:
            if(mask!=7 || list->property("count").toInt()!=4) {fail("collapse all");return;}
            field->forceActiveFocus(); key(Qt::Key_M,Qt::NoModifier,"missing");break;
        case 6:
            if(rowIndex("fixture-missing")!=0 || list->property("count").toInt()!=1) {fail("search collapsed bookmark");return;}
            key(Qt::Key_Down);
            if (!field->hasActiveFocus()) {fail("search lost focus on Down");return;}
            key(Qt::Key_Tab);break;
        case 7:
            if (!list->hasActiveFocus() || list->property("currentIndex").toInt()!=0) {fail("filter to results");return;}
            field->forceActiveFocus(); key(Qt::Key_Z,Qt::NoModifier,"zzzz");p.stage=10;return;
        case 10: {
            auto* empty=sidebar->findChild<QQuickItem*>("placesNoMatches");
            if (list->property("count").toInt() || !empty || !empty->isVisible()) {fail("no results");return;}
            key(Qt::Key_Escape);break;
        }
        case 11:
            if(mask!=7 || rowIndex("fixture-missing")>=0 || list->property("count").toInt()!=4) {fail("filter altered sections");return;}
            list->forceActiveFocus(); key(Qt::Key_End);break;
        case 12:
            if(list->property("currentIndex").toInt()!=3) {fail("last section");return;}
            key(Qt::Key_Home);break;
        case 13:
            if(list->property("currentIndex").toInt()!=0) {fail("first section");return;}
            p.stage=30;return;
        case 8:
            if(mask!=6 || rowIndex("root")<0 || rowIndex("fixture-missing")>=0) {fail("right to expand");return;}
            key(Qt::Key_Down); key(Qt::Key_Left); key(Qt::Key_Return);break;
        case 9:
            if(mask!=7 || rowIndex("root")>=0) {fail("return to collapse");return;}
            p.stage=30;return;
        }
        ++p.stage;return;
    }
    if (phase == "xdg" && p.stage != 30) {
        const auto base = QDir::homePath() + "/..";
        const auto config = base + "/config/";
        const auto dirs = config + "user-dirs.dirs";
        const auto locale = config + "user-dirs.locale";
        const auto scheme = HicsPalette::schemePath(base + "/state");
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(base + "/places-fixture")) {
            fail("not a private XDG fixture"); return;
        }
        if (!ready()) return;
        auto publish = [&](const QString& fileName, const QByteArray& data) {
            QSaveFile file(fileName);
            return file.open(QIODevice::WriteOnly) && file.write(data) == data.size() && file.commit();
        };
        const auto download = entry("XDG_DOWNLOAD_DIR");
        const auto label = download.value("label").toString();
        const auto uri = download.value("uri").toString();
        auto expected = [](const QString& leaf) {
            return QUrl::fromLocalFile(QDir::homePath()+"/"+leaf).toString(QUrl::FullyEncoded);
        };
        if (p.stage == 0) {
            auto* projection = qobject_cast<QAbstractItemModel*>(list->property("model").value<QObject*>());
            auto* field = sidebar->findChild<QQuickItem*>("placesSearch");
            if (!projection || !field) { fail("missing places projection or filter"); return; }
            connect(projection, &QAbstractItemModel::modelReset, this, [] { ++p.resets; });
            const int count = projection->rowCount();
            field->forceActiveFocus();
            QInputMethodEvent query;
            query.setCommitString("mIsSiNg FiXtUrE");
            QCoreApplication::sendEvent(window, &query);
            if (count < 2 || projection->rowCount() != 1) { fail("case insensitive places filter"); return; }
            key(Qt::Key_Escape);
            if (projection->rowCount() != count) { fail("clear places filter"); return; }
            if (label != "Downloads" || uri != expected("Downloads") || QFileInfo::exists(dirs)
                || QFileInfo::exists(locale) || QFileInfo::exists(QDir::homePath()+"/Downloads")) {
                fail("default XDG place or startup side effects"); return;
            }
            if (!publish(dirs, "XDG_DOWNLOAD_DIR=\"$HOME/Загрузки\"\nXDG_MUSIC_DIR=\"$HOME/\"\n")) {
                fail("write user dirs"); return;
            }
            p.stage = 50; return;
        }
        if (p.stage == 50) {
            if (uri != expected("Загрузки")) return;
            if (label != "Downloads" || !entry("XDG_MUSIC_DIR").isEmpty()) {
                fail("missing locale fallback or disabled directory"); return;
            }
            if (!publish(locale, "ru_RU\n")) { fail("write locale"); return; }
            p.stage = 51; return;
        }
        if (p.stage == 51) {
            if (label != "Загрузки") return;
            if (!publish(dirs, "XDG_DOWNLOAD_DIR=\"$HOME/Мои загрузки\"\n")) { fail("replace dirs"); return; }
            p.stage = 52; return;
        }
        if (p.stage == 52) {
            if (label != "Мои загрузки" || uri != expected(label)) return;
            if (!QFile::remove(locale)) { fail("remove locale"); return; }
            p.stage = 53; return;
        }
        if (p.stage == 53) {
            if (label != "Downloads" || uri != expected("Мои загрузки")) return;
            if (!publish(locale,"ru_RU\n")) { fail("recreate locale"); return; }
            QFile source(base + "/expected.json");
            if (!source.open(QIODevice::ReadOnly) || !publish(scheme,source.readAll())) { fail("replace palette"); return; }
            if (narrow) togglePlacesKey();
            p.stage = 54; return;
        }
        if (label != "Мои загрузки" || (narrow && !drawer->property("opened").toBool())) return;
        auto* theme = root->property("themeTokens").value<QObject*>();
        if (!theme) { fail("window Theme singleton"); return; }
        QFile source(base + "/expected.json");
        if (!source.open(QIODevice::ReadOnly)) { fail("read reference roles"); return; }
        const auto roles = QJsonDocument::fromJson(source.readAll()).object().value("colours").toObject();
        if (root->property("color").value<QColor>() != QColor("#"+roles.value("surface").toString())) return;
        for (const auto& role : hicsFallbackColours().keys()) {
            auto prefixed = role;
            prefixed[0] = prefixed.at(0).toUpper();
            const auto colour = QColor("#"+roles.value(role).toString());
            if (theme->property(qPrintable(role)).value<QColor>() != colour
                || theme->property(qPrintable("m"+prefixed)).value<QColor>() != colour) {
                qWarning()<<"role mismatch"<<role;
                fail("canonical and prefixed theme roles"); return;
            }
        }
        if (!focusEntry("XDG_DOWNLOAD_DIR")) { fail("focus Downloads"); return; }
        auto* button = visualChild(list, "place-XDG_DOWNLOAD_DIR");
        if (!button || button->property("text").toString()!=label || !frameReady()) return;
        if (p.resets) { fail("places projection reset"); return; }
        std::fprintf(stderr,"PASS XDG defaults, replace, disable, locale recreation, 74 live Theme role pairs\n");
        p.stage = 30; return;
    }
    if (p.stage == 80) {
        if (!ready() || (narrow && !drawer->property("opened").toBool()) || !frameReady()) return;
        auto* button = sidebar->findChild<QQuickItem*>("importBookmarksButton");
        if (!button || !button->isVisible()) { fail("missing import action"); return; }
        p.stage = 81;
        if (phase == "import-again") {
            button->forceActiveFocus();
            key(Qt::Key_Space);
        } else if (!pointer(button)) fail("import click");
        return;
    }
    if (p.stage == 81 && phase != "import-bad") {
        if (!ready() || !frameReady()) return;
        auto* action = sidebar->findChild<QQuickItem*>(phase == "import" ? "confirmBookmarkImport" : "cancelBookmarkImport");
        if (!action || !action->isVisible() || !action->isEnabled()) { fail("missing import preview"); return; }
        p.stage = 82;
        if (!pointer(action)) fail("import review click");
        return;
    }
    if (p.stage == 81 || p.stage == 82) {
        if (!ready() || !frameReady()) return;
        if (phase == "import-bad") {
            if (places->property("error").toString() != "import") { fail("malformed XBEL accepted"); return; }
        } else {
            auto* notice = sidebar->findChild<QQuickItem*>("bookmarkImportNotice");
            const auto counts = places->property("importResult").toString();
            if (!notice || !notice->isVisible() || notice->property("text").toString().isEmpty()
                || counts != (phase == "import" ? "2,2,1" : "0,4,1")) { fail("incorrect import counts"); return; }
        }
        p.stage = 30;
        return;
    }
    if (p.stage == 0) {
        if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../places-fixture")) { fail("not a private fixture"); return; }
        if (!ready()) return;
        if (!places->property("error").toString().isEmpty()) { fail("initial places error"); return; }
        if (entry("fixture-missing").isEmpty() || entry("fixture-missing").value("available").toBool()) { fail("missing bookmark was removed or marked available"); return; }
        if (phase.startsWith("import")) {
            if (narrow) togglePlacesKey();
            p.stage = 80;
            return;
        }
        if (phase == "pointer-read") {
            if (entry("fixture-b").value("bookmarkIndex").toInt() != 0 || entry("fixture-a").value("bookmarkIndex").toInt() != 1) { fail("pointer restart order/id lost"); return; }
            if (narrow) togglePlacesKey();
            p.stage = 30; return;
        }
        if (phase == "pointer-write") {
            if (entry("fixture-a").value("bookmarkIndex").toInt() != 0 || entry("fixture-b").value("bookmarkIndex").toInt() != 1) { fail("invalid adjacent custom bookmark fixture"); return; }
            if (narrow) togglePlacesKey();
            p.stage = 100; return;
        }
        if (phase == "read") {
            if (entry("home").value("label").toString() != "Renamed home" || entry("home").value("bookmarkId").toString().isEmpty()) { fail("restart lost label/id"); return; }
            // Atomic outside replacement must be observed without refresh or page recreation.
            const QString path = qEnvironmentVariable("XDG_CONFIG_HOME") + "/hics-fm/bookmarks.toml";
            QFile input(path); if (!input.open(QIODevice::ReadOnly)) { fail("cannot read private bookmarks"); return; }
            QByteArray bytes = input.readAll(); input.close();
            if (!bytes.contains("Missing fixture")) { fail("missing outside-change target"); return; }
            bytes.replace("Missing fixture", "Externally changed");
            QSaveFile output(path); if (!output.open(QIODevice::WriteOnly) || output.write(bytes) != bytes.size() || !output.commit()) { fail("outside atomic write failed"); return; }
            p.stage = 20; return;
        }
        if (phase != "write") { fail("unknown phase"); return; }
        if (narrow) { togglePlacesKey(); p.stage = 10; return; }
        p.stage = 1; return;
    }
    // Native window input only: never invoke a reorder/drop handler as a gesture.
    auto sendMouse = [&](QEvent::Type type, QPointF at, Qt::MouseButtons buttons) {
        QMouseEvent event(type, at, window->mapToGlobal(at), type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton, buttons, Qt::NoModifier);
        event.setTimestamp(++p.timestamp);
        QCoreApplication::sendEvent(window, &event);
    };
    auto visibleCentre = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto at = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        for (auto* ancestor = item->parentItem(); ancestor; ancestor = ancestor->parentItem())
            if (ancestor->clip() && !ancestor->contains(ancestor->mapFromScene(at))) return false;
        return window->contentItem()->contains(window->contentItem()->mapFromScene(at));
    };
    if (p.stage == 100) {
        if ((narrow && !drawer->property("opened").toBool()) || !frameReady() || list->property("moving").toBool()) return;
        auto* a = visualChild(sidebar, "place-fixture-a");
        auto* b = visualChild(sidebar, "place-fixture-b");
        if (!visibleCentre(a) || !visibleCentre(b)) {
            if (++p.wheels > 12) { fail("custom bookmark pair not pointer-visible after wheel"); return; }
            const auto at = list->mapToScene(QPointF(list->width()/2, list->height()/2));
            sendMouse(QEvent::MouseMove, at, Qt::NoButton);
            QWheelEvent wheel(at, window->mapToGlobal(at), QPoint(), QPoint(0, -240), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            wheel.setTimestamp(++p.timestamp); QCoreApplication::sendEvent(window, &wheel);
            p.barrierStage = -1; return;
        }
        p.dragStart = a->mapToScene(QPointF(a->width()/2, a->height()/2));
        p.dragEnd = b->mapToScene(QPointF(b->width()/2, b->height()/2));
        sendMouse(QEvent::MouseMove, p.dragStart, Qt::NoButton);
        sendMouse(QEvent::MouseButtonPress, p.dragStart, Qt::LeftButton);
        if (!a->property("down").toBool()) { fail("drag source press not delivered"); return; }
        p.stage = 101; return;
    }
    if (p.stage == 101 || p.stage == 105) {
        if (!frameReady()) return;
        sendMouse(QEvent::MouseMove, p.dragStart + QPointF(24, 0), Qt::LeftButton);
        p.stage = p.stage == 101 ? 102 : 106; return;
    }
    if (p.stage == 102 || p.stage == 106) {
        if (!frameReady()) return;
        auto* b = visualChild(sidebar, "place-fixture-b");
        if (!visibleCentre(b)) { fail("drag target became clipped"); return; }
        p.dragEnd = b->mapToScene(QPointF(b->width()/2, b->height()/2));
        sendMouse(QEvent::MouseMove, p.dragEnd, Qt::LeftButton);
        p.stage = p.stage == 102 ? 103 : 107; return;
    }
    if (p.stage == 103) {
        if (!frameReady()) return;
        if (!sidebar->property("reorderActive").toBool()) {
            std::fprintf(stderr, "places drag before Escape: drawerOpened=%d position=%.3f policy=%d focus=%s(%s)\n",
                drawer->property("opened").toBool(), drawer->property("position").toDouble(), drawer->property("closePolicy").toInt(),
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "<none>",
                window->activeFocusItem() ? window->activeFocusItem()->metaObject()->className() : "<none>");
            fail("bookmark reorder lost pointer grab before Escape"); return;
        }
        key(Qt::Key_Escape);
        if (sidebar->property("reorderActive").toBool()) { fail("Escape did not cancel active bookmark reorder"); return; }
        sendMouse(QEvent::MouseButtonRelease, p.dragEnd, Qt::NoButton);
        p.stage = 104; return;
    }
    if (p.stage == 104) {
        if (!ready() || !frameReady()) return;
        if (narrow && !drawer->property("opened").toBool()) { fail("Escape cancellation closed Places drawer"); return; }
        if (model->property("location").toString() != QDir::homePath()) { fail("canceled bookmark drag navigated"); return; }
        if (entry("fixture-a").value("bookmarkIndex").toInt() != 0 || entry("fixture-b").value("bookmarkIndex").toInt() != 1) { fail("Escape drag cancellation persisted a reorder"); return; }
        auto* a = visualChild(sidebar, "place-fixture-a");
        if (!visibleCentre(a)) { fail("second drag source clipped"); return; }
        p.dragStart = a->mapToScene(QPointF(a->width()/2, a->height()/2));
        sendMouse(QEvent::MouseMove, p.dragStart, Qt::NoButton);
        sendMouse(QEvent::MouseButtonPress, p.dragStart, Qt::LeftButton);
        if (!a->property("down").toBool()) { fail("second drag source press not delivered"); return; }
        p.stage = 105; return;
    }
    if (p.stage == 107) {
        if (!frameReady()) return;
        sendMouse(QEvent::MouseButtonRelease, p.dragEnd, Qt::NoButton);
        p.stage = 108; return;
    }
    if (p.stage == 108) {
        if (!ready() || !frameReady()) return;
        if (model->property("location").toString() != QDir::homePath()) { fail("bookmark drop navigated instead of only reordering"); return; }
        if (entry("fixture-a").value("bookmarkIndex").toInt() != 1 || entry("fixture-b").value("bookmarkIndex").toInt() != 0) { fail("native pointer drop did not commit exactly one reorder"); return; }
        p.stage = 30; return;
    }
    if (p.stage == 10) { if (!drawer->property("opened").toBool() || !frameReady()) return; p.stage = 1; }
    if (p.stage == 1) {
        if (!frameReady()) return;
        if (!pointer(visualChild(sidebar, "place-root"))) { fail("cannot click root destination"); return; }
        p.stage = 2; return;
    }
    if (p.stage == 2) {
        if (!ready()) return;
        if (model->property("location").toString() != "/") { fail("root destination did not navigate"); return; }
        if (narrow && drawer->property("visible").toBool()) return;
        if (!pointer(root->findChild<QQuickItem*>("homeButton"))) { fail("cannot return Home"); return; }
        p.stage = 3; return;
    }
    if (p.stage == 3) {
        if (!ready() || model->property("location").toString() != QDir::homePath()) return;
        key(Qt::Key_D, Qt::ControlModifier); p.stage = 4; return;
    }
    if (p.stage == 4 || p.stage == 6) {
        if (!editor->property("opened").toBool() || !frameReady()) return;
        p.modalDrawerVisible = drawer->property("visible").toBool();
        p.modalPlacesVisible = root->property("placesVisible").toBool();
        togglePlacesKey(); p.stage = p.stage == 4 ? 40 : 60; return;
    }
    if (p.stage == 40 || p.stage == 60) {
        // A file watcher may still be refreshing Places after quick pin.
        if (!ready() || !frameReady()) return;
        if (!editor->property("opened").toBool() || drawer->property("visible").toBool() != p.modalDrawerVisible
            || root->property("placesVisible").toBool() != p.modalPlacesVisible) { fail("F9 changed Places behind modal bookmark editor"); return; }
        name->forceActiveFocus(); key(Qt::Key_A, Qt::ControlModifier);
        key(Qt::Key_unknown, Qt::NoModifier, p.stage == 40 ? "Saved home" : "Renamed home");
        if (!pointer(save)) { fail("cannot click bookmark Save"); return; }
        p.stage = p.stage == 40 ? 5 : 7; return;
    }
    if (p.stage == 5) {
        if (!ready() || editor->property("visible").toBool()) return;
        if (entry("home").value("label").toString() != "Saved home") { fail("add did not publish committed label"); return; }
        if (!focusEntry("home")) { fail("cannot focus saved Home bookmark"); return; }
        key(Qt::Key_F2); p.stage = 6; return;
    }
    if (p.stage == 7) {
        if (!ready() || editor->property("visible").toBool()) return;
        if (entry("home").value("label").toString() != "Renamed home") { fail("rename not committed"); return; }
        if (!p.altRenameTested) {
            // REQ-KBD-040: F2 bookmark rename also has its non-F alternative.
            if (!focusEntry("home")) { fail("cannot focus Home for rename alternative"); return; }
            p.altRenameTested = true;
            p.focusWait = 0;
            key(Qt::Key_R, Qt::ControlModifier | Qt::AltModifier);
            p.stage = 71;
            return;
        }
        if (!focusEntry("home")) { fail("cannot focus Home for reorder"); return; }
        key(Qt::Key_Up, Qt::AltModifier); p.stage = 8; return;
    }
    if (p.stage == 71) {
        if (!editor->property("opened").toBool()) {
            if (++p.focusWait < 20) return;
            fail("Ctrl+Alt+R did not open bookmark rename");
            return;
        }
        p.focusWait = 0;
        key(Qt::Key_Escape);
        p.stage = 72;
        return;
    }
    if (p.stage == 72) {
        if (editor->property("visible").toBool()) return;
        p.stage = 7;
        return;
    }
    if (p.stage == 8) {
        if (!ready()) return;
        if (entry("home").value("bookmarkIndex").toInt() != 1) { fail("Alt Up did not persist order"); return; }
        if (!focusEntry("XDG_DOCUMENTS_DIR")) { fail("cannot focus Documents bookmark"); return; }
        key(Qt::Key_Delete); p.stage = 9; return;
    }
    if (p.stage == 9) {
        if (!ready()) return;
        if (!entry("XDG_DOCUMENTS_DIR").value("bookmarkId").toString().isEmpty()) { fail("Delete did not remove only bookmark"); return; }
        if (!QFileInfo(QDir::homePath() + "/Documents").isDir()) { fail("bookmark Delete removed folder"); return; }
        // REQ-A11Y-017: removing the focused bookmark row keeps focus in the list.
        auto* active = qobject_cast<QQuickItem*>(window->activeFocusItem());
        if (!active || (active != list && !list->isAncestorOf(active) && !sidebar->isAncestorOf(active))) {
            if (++p.focusWait < 20) return;
            fail("focus lost after removing the focused bookmark row");
            return;
        }
        p.focusWait = 0;
        if (narrow && !drawer->property("opened").toBool()) return;
        togglePlacesKey(); p.stage = 11; return;
    }
    if (p.stage == 11) {
        if ((narrow && drawer->property("visible").toBool()) || (!narrow && root->property("placesVisible").toBool())) return;
        togglePlacesKey(); p.stage = 12; return;
    }
    if (p.stage == 12) {
        if ((narrow && !drawer->property("opened").toBool()) || (!narrow && !root->property("placesVisible").toBool()) || !frameReady()) return;
        p.stage = 30; return;
    }
    if (p.stage == 20) {
        if (!ready() || entry("fixture-missing").value("label").toString() != "Externally changed") return;
        if (entry("fixture-missing").value("available").toBool()) { fail("outside update lost unavailable state"); return; }
        if (narrow) togglePlacesKey();
        p.stage = 30; return;
    }
    if (p.stage == 30) {
        if ((narrow && phase!="sections-tag-read" && !drawer->property("opened").toBool()) || !frameReady()) return;
        if (phase != "import-bad" && !places->property("error").toString().isEmpty()) { fail("unexpected final places error"); return; }
        const auto rows = entries();
        QFile report(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".json");
        if (!report.open(QIODevice::WriteOnly) || report.write(QJsonDocument(rows).toJson()) < 0) { fail("cannot write oracle snapshot"); return; }
        report.close();
        p.stage = -1;
        m_copyJobGrab = window->contentItem()->grabToImage();
        if (!m_copyJobGrab) { fail("cannot grab real root"); return; }
        connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this, phase] {
            const bool saved = m_copyJobGrab->saveToFile(qEnvironmentVariable("HICS_FM_SMOKE_OUTPUT") + ".png");
            m_copyJobGrab.clear();
            if (!saved) { finishSmoke(893); return; }
            std::fprintf(stderr, "PASS: places %s real-root input and committed state\n", qPrintable(phase));
            finishSmoke(0);
        });
    }
    return;
}
