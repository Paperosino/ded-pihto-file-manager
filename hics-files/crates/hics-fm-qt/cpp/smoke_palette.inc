if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_PALETTE") || qEnvironmentVariableIsSet("HICS_FM_SMOKE_KEYBOARD")) {
    static int step = 0;
    static QElapsedTimer timer;
    if (!timer.isValid()) timer.start();
    auto *palette = root->findChild<QObject*>("commandPalette");
    auto *input = root->findChild<QQuickItem*>("commandQuery");
    auto *address = root->findChild<QQuickItem*>("addressField");
    auto *view = root->findChild<QQuickItem*>("folderView");
    auto *list = root->findChild<QQuickItem*>("commandResults");
    auto fail = [&](const char *why) {
        qWarning() << "palette" << step << why << window->activeFocusItem()
            << (palette ? palette->property("selectedCode") : QVariant())
            << (input ? input->property("text") : QVariant());
        finishSmoke(480);
    };
    if (!palette || !input || !view || !address || !list) { fail("missing object");return; }
    if (timer.elapsed()>(qEnvironmentVariableIsSet("HICS_FM_SMOKE_KEYBOARD") ? 17000 : 9000)) { fail("timeout");return; }
    if (step==99) return;
    QTimer::singleShot(40,this,&SmokeProbe::check);
    if (model->property("busy").toBool() || (step < 20 && model->property("count").toInt()!=3)) return;
    auto key = [&](int code, Qt::KeyboardModifiers mods=Qt::NoModifier, const QString &text={}) {
        for (auto type : {QEvent::KeyPress,QEvent::KeyRelease}) {
            QKeyEvent event(type,code,mods,text);
            QCoreApplication::sendEvent(window,&event);
        }
    };
    auto click = [&](QQuickItem *item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        const auto p = item->mapToScene(item->boundingRect().center());
        for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
            QMouseEvent event(type,p,window->mapToGlobal(p.toPoint()),type==QEvent::MouseMove?Qt::NoButton:Qt::LeftButton,
                type==QEvent::MouseButtonPress?Qt::LeftButton:Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&event);
        }
        return true;
    };
    const bool ru=qEnvironmentVariable("HICS_FM_UI_LANGUAGE")=="ru";
    const auto selected=palette->property("selectedCode").toString();
    const auto query=[&](const QString& text){ key(Qt::Key_A, Qt::ControlModifier);key(Qt::Key_unknown,Qt::NoModifier,text); };
    // A hidden popup must not track every registry invalidation during navigation.
    if (!palette->property("visible").toBool() && list->property("count").toInt() != 0) {
        fail("hidden palette retained results"); return;
    }
    #include "smoke_key_editor.inc"
    static int initialZoom = -1;
    static int focusTabs = 0, arrowPhase = 0;
    switch(step) {
    case 0: {
        QString folded;
        if(!QMetaObject::invokeMethod(model,"commandKey",Q_RETURN_ARG(QString,folded),
                Q_ARG(QString,QString::fromUtf8("Straße"))) || folded!="strasse") {
            fail("full case fold");return;
        }
        if (qEnvironmentVariableIsSet("HICS_FM_PALETTE_BENCH")) {
            auto* registry=root->findChild<QObject*>("actionRegistry");
            if (!registry) {fail("no registry");return;}
            QVariantList extra;
            const int base = registry->property("actionCount").toInt();
            if (base < 33 || base > 500) {fail("unexpected action count");return;}
            for (int i=base;i<500;++i) {
                extra.append(QVariantMap{{"code",QString("test%1").arg(i)},{"title",QString("Benchmark %1").arg(i)},
                    {"symbol","folder"},{"keys",QStringList{}},{"reason","fixture"}});
            }
            if (!registry->setProperty("providerActions",extra)) {fail("fixture injection");return;}
            view->forceActiveFocus();
            step=30;
            QElapsedTimer started;started.start();
            key(Qt::Key_K,Qt::ControlModifier);
            if (!input->hasActiveFocus() || !palette->property("visible").toBool()
                || list->property("count").toInt()!=500 || !QMetaObject::invokeMethod(list,"forceLayout")) {
                qWarning()<<"bench"<<list->property("count")<<palette->property("visible");
                fail("500 commands not interactive");return;
            }
            qInfo()<<"palette interactive us"<<started.nsecsElapsed()/1000;
            return;
        }
        if (qEnvironmentVariableIsSet("HICS_FM_PALETTE_ZOOM")) {
            initialZoom = view->property("zoomLevel").toInt();
            view->forceActiveFocus();
            step=40;key(Qt::Key_K,Qt::ControlModifier);return;
        }
        address->forceActiveFocus();
        ++step;key(Qt::Key_K,Qt::ControlModifier);return;
    }
    case 40:
        if (!input->hasActiveFocus()) return;
        step=46;query("ctrl+v");return;
    case 46: {
        auto *paste=qvariant_cast<QQuickItem*>(list->property("currentItem"));
        if(selected!="paste" || !paste || !paste->isEnabled()) {fail("palette blocks paste");return;}
        step=41;query("ctrl+=");return;
    }
    case 41:
        if (selected!="zoomIn") {fail("zoom shortcut search");return;}
        ++step;key(Qt::Key_Return);return;
    case 42:
        if (palette->property("visible").toBool() || view->property("zoomLevel").toInt()!=initialZoom+1) return;
        ++step;key(Qt::Key_K,Qt::ControlModifier);return;
    case 43:
        if (!input->hasActiveFocus()) return;
        ++step;query("ctrl+0");return;
    case 44:
        if (selected!="zoomReset" || !click(qvariant_cast<QQuickItem*>(list->property("currentItem")))) {
            fail("zoom reset click");return;
        }
        ++step;return;
    case 45:
        if (palette->property("visible").toBool() || view->property("zoomLevel").toInt()!=initialZoom) return;
        qInfo()<<"PASS command palette zoom via keyboard and reset via pointer";
        step=30;return;
    case 1:
        if (!input->hasActiveFocus()) return;
        ++step;query(ru?"КОПИРОВАТЬ":"COPY");return;
    case 2: {
        if(selected!="copy") {fail("exact command");return;}
        auto* current=qvariant_cast<QQuickItem*>(list->property("currentItem"));
        if (!current || current->isEnabled() || current->property("objectName").toString()!="command-copy") {
            fail("disabled result missing");return;
        }
        ++step;key(Qt::Key_Return);return;
    }
    case 3:
        if(!input->hasActiveFocus()) {fail("disabled command executed");return;}
        ++step;query(ru?">дер":">tre");return;
    case 4:
        if(selected!="tree") {fail("prefix");return;}
        ++step;key(Qt::Key_Tab);return;
    case 5:
        if(input->property("text").toString()!=(ru?"Дерево":"Tree") || view->property("mode")=="tree") {fail("Tab");return;}
        ++step;key(Qt::Key_Return);return;
    case 6:
        if(palette->property("visible").toBool() || view->property("mode")!="tree")return;
        address->forceActiveFocus();
        ++step;key(Qt::Key_P,Qt::ControlModifier|Qt::ShiftModifier);return;
    case 7:
        if(!input->hasActiveFocus() || selected!="tree")return;
        ++step;query(ru?"СПИСОК":"LIST");return;
    case 8:
        if(selected!="list") {fail("MRU displaced exact result");return;}
        ++step;key(Qt::Key_Escape);return;
    case 9:
        if(palette->property("visible").toBool() || !address->hasActiveFocus())return;
        if(click(root->findChild<QQuickItem*>("selectionButton")))++step;
        return;
    case 10:
        if(click(root->findChild<QQuickItem*>("commandPaletteAction")))++step;
        return;
    case 11:
        if(!input->hasActiveFocus())return;
        focusTabs = 0;
        arrowPhase = 0;
        ++step;key(Qt::Key_Tab);return;
    case 12: {
        auto* focusItem = qobject_cast<QQuickItem*>(window->activeFocusItem());
        const bool onList = list->hasActiveFocus() || (focusItem && list->isAncestorOf(focusItem));
        if (arrowPhase == 0) {
            if (!onList) {
                if (++focusTabs > 8) { fail("Tab did not reach results"); return; }
                key(Qt::Key_Tab); return;
            }
            focusTabs = 0;
            if (list->property("currentIndex").toInt()!=0) { fail("initial result"); return; }
            arrowPhase = 1;
            key(Qt::Key_Down); return;
        }
        if (!onList || list->property("currentIndex").toInt()!=1) { fail("arrow"); return; }
        arrowPhase = 2;
        ++step;key(Qt::Key_Up);return;
    }
    case 13:
        if(selected!="tree"){fail("order");return;}
        if (qEnvironmentVariableIsSet("HICS_FM_PALETTE_ROUTES")) {
            ++step;key(Qt::Key_Escape);return;
        }
        step=99;
        m_grab=window->contentItem()->grabToImage();
        if(!m_grab){fail("grab");return;}
        connect(m_grab.data(),&QQuickItemGrabResult::ready,this,[this] {
            if(!m_grab->saveToFile(m_output)){finishSmoke(481);return;}
            qInfo()<<"PASS command palette";
            finishSmoke(0);
        });
        return;
    case 14:
        if (palette->property("visible").toBool()) return;
        ++step;
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) key(Qt::Key_Question, Qt::ControlModifier);
        else key(Qt::Key_F1);
        return;
    case 15:
        if (!input->hasActiveFocus() || !palette->property("helpMode").toBool()) return;
        ++step;query("ctrl+alt+f11");return;
    case 16:
        if (selected!="newFile" || list->property("count").toInt()!=1) {fail("custom binding");return;}
        ++step;key(Qt::Key_Escape);return;
    case 17:
        if (palette->property("visible").toBool()) return;
        ++step;key(Qt::Key_K,Qt::ControlModifier);return;
    case 18:
        if (!input->hasActiveFocus())return;
        ++step;query("~/folder");return;
    case 19:
        if (selected!="path") {fail("path");return;}
        ++step;key(Qt::Key_Return);return;
    case 20:
        if (palette->property("visible").toBool() || model->property("location").toString()!=QDir::homePath()+"/folder") return;
        ++step;key(Qt::Key_K,Qt::ControlModifier);return;
    case 21:
        if (!input->hasActiveFocus())return;
        ++step;query("split");return;
    case 22:
        if (selected!="split"){fail("split");return;}
        ++step;key(Qt::Key_Return);return;
    case 23:
        if (!root->property("splitOpen").toBool() || palette->property("visible").toBool())return;
        ++step;
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) key(Qt::Key_F11, Qt::ControlModifier | Qt::ShiftModifier);
        else key(Qt::Key_F11);
        return;
    case 24:
        if(window->visibility()!=QWindow::FullScreen)return;
        ++step;key(Qt::Key_K,Qt::ControlModifier);return;
    case 25:
        if(!input->hasActiveFocus())return;
        ++step;query("fullscreen");return;
    case 26:
        if(selected!="fullscreen"){fail("full screen action");return;}
        ++step;key(Qt::Key_Return);return;
    case 27:
        if(window->visibility()==QWindow::FullScreen || palette->property("visible").toBool())return;
        qInfo()<<"PASS F11 and command palette fullscreen";
        [[fallthrough]];
    case 30:
        step=99;
        m_grab=window->contentItem()->grabToImage();
        if(!m_grab){fail("split grab");return;}
        connect(m_grab.data(),&QQuickItemGrabResult::ready,this,[this] {
            if(!m_grab->saveToFile(m_output)){finishSmoke(482);return;}
            qInfo()<<"PASS command palette routes";
            finishSmoke(0);
        });
        return;
    }
    return;
}
