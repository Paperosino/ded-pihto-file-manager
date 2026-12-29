// Real menu, editor and shortcuts. Observe the actual selected model roles.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PATTERN") == 1) {
    static int stage = 0;
    if(stage < 0) return;
    static QElapsedTimer deadline;
    static bool dispatch = false;
    if (dispatch) return;
    QScopedValueRollback<bool> guard(dispatch, true);
    if (!deadline.isValid()) deadline.start();
    auto *dialog = root->findChild<QObject*>("patternDialog");
    auto *rows = qobject_cast<QAbstractItemModel*>(model);
    auto fail = [&](const char *why) {
        std::fprintf(stderr, "pattern stage=%d count=%d failure=%d: %s\n", stage,
            model->property("selectedCount").toInt(), dialog ? dialog->property("failure").toInt() : -1, why);
        qWarning() << "pattern focus" << window->activeFocusItem() << "modal" << root->property("anyModalOpen") << "dialog" << dialog->property("visible") << "action" << dialog->property("action");
        finishSmoke(76);
    };
    if (deadline.elapsed() > 9000) { fail("timeout"); return; }
    QTimer::singleShot(35, this, &SmokeProbe::check);
    if (!dialog || !rows || rows->rowCount()!=3 || !root->property("fontsReady").toBool()
        || model->property("busy").toBool() || (dialog->property("pending").toBool() && stage != 31)) return;
    auto key = [&](int code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, mods), release(QEvent::KeyRelease, code, mods);
        QCoreApplication::sendEvent(window, &press);
        QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](const char *name) {
        auto locate = [&](QQuickItem *parent,auto &&self) -> QQuickItem* {
            if (!parent || !parent->isVisible()) return nullptr;
            if (parent->objectName()==QString::fromLatin1(name)) return parent;
            for (auto *child:parent->childItems()) if(auto *found=self(child,self)) return found;
            return nullptr;
        };
        auto *item=locate(window->contentItem(),locate);
        if (!item || !item->isVisible() || !item->isEnabled() || !item->window()) return false;
        const auto p=item->mapToScene(item->boundingRect().center());
        const QPointF global = window->mapToGlobal(p);
        static quint64 timestamp = 0;
        timestamp = std::max(timestamp, quint64(deadline.elapsed())) + 1;
        for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
            QMouseEvent event(type,p,global,type==QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                type==QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton,Qt::NoModifier);
            event.setTimestamp(timestamp++);
            QCoreApplication::sendEvent(window,&event);
        }
        return true;
    };
    auto selected = [&](int mask) {
        const int role=rows->roleNames().key("isSelected",-1);
        int actual=0;
        for(int i=0;i<3;++i) if(rows->data(rows->index(i,0),role).toBool()) actual|=1<<i;
        return role>=0 && actual==mask;
    };
    const bool open=dialog->property("visible").toBool();
    auto type = [&](const QString &text) {
        auto *field=root->findChild<QQuickItem*>("selectionPattern");
        if (!field || !field->hasActiveFocus()) return false;
        key(Qt::Key_A,Qt::ControlModifier);
        QInputMethodEvent input;
        input.setCommitString(text);
        QCoreApplication::sendEvent(window,&input);
        return field->property("text").toString()==text;
    };
    auto shortcut = [&] { key(Qt::Key_S,Qt::ControlModifier|Qt::ShiftModifier); };
    if (qEnvironmentVariableIsSet("HICS_FM_TEST_PATTERN_PROGRESS")) {
        static QElapsedTimer latency;
        static QImage frame;
        static qint64 frameNs = 0;
        static bool acknowledged = false;
        if (stage == 0) { stage = 30; shortcut(); return; }
        if (stage == 30) {
            if (!open || model->property("refreshing").toBool()
                || model->property("sorting").toBool() || !type("*")) return;
            stage = 31;
            latency.start();
            key(Qt::Key_Return);
            return;
        }
        if (stage == 31) {
            auto *note = root->findChild<QQuickItem*>("patternStatus");
            auto *stop = root->findChild<QQuickItem*>("patternCancel");
            if (!open || !dialog->property("pending").toBool() || !selected(0)) {
                fail("premature publication"); return;
            }
            if (!note || !stop || !note->isVisible() || !stop->isVisible() || !stop->isEnabled()
                || note->property("text").toString() != QCoreApplication::translate("PropertiesDialog", "Working…"))
                return;
            if (!frameNs) {
                frame = window->grabWindow();
                frameNs = latency.nsecsElapsed();
                if (frame.isNull() || frameNs > 200000000) { fail("late pattern progress"); return; }
            }
            if (latency.elapsed() <= 250) return;
            auto *projection = qobject_cast<FolderModelShim*>(rows);
            if (!projection) { fail("missing cancellation observer"); return; }
            projection->publicationObserver = [](uint64_t) {
                acknowledged = true;
                qInfo() << "ACK pattern stop before delivery";
            };
            stage = 32;
            if (qEnvironmentVariable("HICS_FM_TEST_PATTERN_PROGRESS") == "escape")
                key(Qt::Key_Escape);
            else if (!click("patternCancel")) fail("pattern stop");
            return;
        }
        if (stage == 32) {
            // A retry also cancels the previous token. Never let it mask a lost click.
            if (!acknowledged) return;
            if (open || dialog->property("source").value<QObject*>()) return;
            if (!selected(0)) { fail("cancelled selection"); return; }
            stage = 33;
            shortcut();
            return;
        }
        if (stage == 33) {
            if (!open || !type("*.txt")) return;
            stage = 34;
            key(Qt::Key_Return);
            return;
        }
        if (open || dialog->property("source").value<QObject*>()) return;
        if (!selected(6) || !frame.save(m_output)) { fail("selection retry"); return; }
        qInfo() << "PASS pattern progress frame_ns" << frameNs;
        stage = -1;
        finishSmoke(0);
        return;
    }
    if (qEnvironmentVariableIsSet("HICS_FM_TEST_CANCEL_PUBLICATION")) {
        static QMetaObject::Connection observed;
        static int changes = 0;
        static bool cancelled = false;
        static quint64 ticket = 0;
        if (stage == 0) { shortcut(); ++stage; return; }
        if (stage == 1) {
            if (!open || model->property("refreshing").toBool() || model->property("sorting").toBool()) return;
            auto* projection = qobject_cast<FolderModelShim*>(rows);
            if (!projection || !selected(0)) { fail("initial state"); return; }
            observed = QObject::connect(rows, &QAbstractItemModel::dataChanged, this, [] { ++changes; });
            projection->publicationObserver = [model](uint64_t generation) {
                ticket = generation;
                cancelled = QMetaObject::invokeMethod(model, "cancelPattern", Qt::DirectConnection);
            };
            stage = 2;
            if (!QMetaObject::invokeMethod(model, "selectPattern", Q_ARG(QString, QStringLiteral("*")),
                                           Q_ARG(int, 0), Q_ARG(bool, false))) fail("start cancel");
            return;
        }
        if (!cancelled) return;
        if (stage == 2) {
            if (!ticket || changes || !selected(0)) { fail("late dataChanged"); return; }
            stage = 3;
            if (!type("*")) { fail("control editor"); return; }
            key(Qt::Key_Return);
            return;
        }
        if (!changes) return;
        if (!selected(7) || !window->grabWindow().save(m_output)) { fail("control selection"); return; }
        QObject::disconnect(observed);
        qInfo() << "PASS cancelled publication silent, live control emitted dataChanged" << ticket;
        stage = -1;
        finishSmoke(0);
        return;
    }
    switch(stage) {
    case 0: if(click("selectionButton")) ++stage; break;
    case 1: {
        // A visible delegate still moves during the menu entrance transition.
        auto *menu = root->findChild<QObject*>("selectionMenu");
        if (menu && menu->property("opened").toBool() && click("selectPatternAction"))
            ++stage;
        break;
    }
    case 2: if(open && type("file{2,10}.txt")) { ++stage; key(Qt::Key_Return); } break;
    case 3:
        if(open || dialog->property("source").value<QObject*>()) break;
        if(!selected(6)) { fail("replace"); return; }
        ++stage; shortcut(); break;
    case 4: if(open && type("[z-a]")) { ++stage; key(Qt::Key_Return); } break;
    case 5:
        if(dialog->property("failure").toInt()!=1) break;
        if(!open || !selected(6) || !window->grabWindow().save(m_output)) { fail("invalid applied"); return; }
        if(type("folder") && click("patternOption1")) ++stage;
        break;
    case 6: if(dialog->property("action").toInt()==1 && click("patternApply")) ++stage; break;
    case 7:
        if(open || dialog->property("source").value<QObject*>()) break;
        if(!selected(7)) { fail("add"); return; }
        ++stage; shortcut(); break;
    case 8: if(open && type("file?.txt") && click("patternOption2")) ++stage; break;
    case 9: if(dialog->property("action").toInt()==2 && click("patternApply")) ++stage; break;
    case 10:
        if(open || dialog->property("source").value<QObject*>()) break;
        if(!selected(5)) { fail("subtract"); return; }
        ++stage; shortcut(); break;
    case 11: if(open && type("*")) { ++stage; key(Qt::Key_Escape); } break;
    default:
        if(open || dialog->property("source").value<QObject*>()) break;
        if(!selected(5)) { fail("Escape changed selection"); return; }
        std::fprintf(stderr,"PASS pattern menu keyboard invalid replace add subtract cancel\n");
        stage=-1;
        finishSmoke(0);
    }
    return;
}
