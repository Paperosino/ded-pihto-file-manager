    if (qEnvironmentVariableIntValue("HICS_FM_TEST_MENU")==2) {
        auto *view=root->findChild<QQuickItem*>("folderView");
        auto *dialog=root->findChild<QObject*>("copyDialog");
        auto *job=root->findChild<QObject*>("copyJob");
        auto *start=root->findChild<QQuickItem*>("copyStart");
        auto tick=[this] { QTimer::singleShot(1,this,&SmokeProbe::check); };
        if(!view || !dialog || !job || !start) { finishSmoke(675); return; }
        if (!m_activationStage && model->property("count").toInt()==3 && !model->property("busy").toBool()) {
            // Complete the initial directory layout before timing user input.
            m_activationStage=-1;
            window->grabWindow();
            QTimer::singleShot(0,this,&SmokeProbe::check); return;
        }
        if (m_activationStage==0) { tick(); return; }
        if (m_activationStage==-1) {
            if(model->property("busy").toBool() || model->property("count").toInt()!=3) { tick(); return; }
            auto dir=QUrl::fromLocalFile(QDir::homePath()).toString(QUrl::FullyEncoded);
            auto sources=QString::fromUtf8(QJsonDocument(QJsonArray{dir+"/file2.txt"}).toJson(QJsonDocument::Compact));
            m_activationStage=1;
            m_clickDeadline.start();
            if(!QMetaObject::invokeMethod(root,"beginTransfer",Q_ARG(QVariant,QVariant::fromValue(view)),
                Q_ARG(QVariant,sources),Q_ARG(QVariant,dir),Q_ARG(QVariant,-1),Q_ARG(QVariant,QString()))) {
                finishSmoke(676); return;
            }
            tick(); return;
        }
        if(m_activationStage==1) {
            if (!dialog->property("defaultSkip").toBool() || !start->isEnabled() || !start->hasActiveFocus()) {
                if(m_clickDeadline.elapsed()>1000) {
                    qWarning()<<"conflict waiting"<<dialog->property("visible")<<job->property("conflictRows")<<window->activeFocusItem();
                    finishSmoke(677); return;
                }
                tick(); return;
            }
            auto frame=window->grabWindow();
            auto elapsed=m_clickDeadline.nsecsElapsed();
            qInfo()<<"Conflict to default focus and capture (ns)"<<elapsed;
            if((elapsed>50000000 && !qEnvironmentVariableIsSet("HICS_VISUAL_DIR")) || !frame.save(m_output)) { finishSmoke(678); return; }
            ++m_activationStage;
            for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent ev(type,Qt::Key_Return,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&ev);
            }
            tick(); return;
        }
        const auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
        if(job->property("busy").toBool() || report["phase"].toInt()==0) {
            if (m_clickDeadline.elapsed()>3000) { finishSmoke(679); return; }
            tick(); return;
        }
        QFile file(QDir::homePath()+"/file2.txt");
        if(report["skipped"].toInt(-1)!=1 || report["copied"].toInt(-1)!=0 || report["errors"].toInt(-1)!=0
            || !file.open(QIODevice::ReadOnly) || file.readAll()!="second file") {
            qWarning()<<"unexpected skip"<<report;
            finishSmoke(680); return;
        }
        finishSmoke(window->grabWindow().save(m_output+".result.png")?0:681); return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_TEST_MENU")) {
        auto *view = root->findChild<QQuickItem*>("folderView");
        auto *menu = root->findChild<QObject*>("fileContextMenu");
        auto later = [this] { QTimer::singleShot(40, this, &SmokeProbe::check); };
        if (!view || (m_activationStage < 2 ? menu != nullptr : !menu)) { finishSmoke(670); return; }
        if (model->property("busy").toBool() || model->property("count").toInt()!=1000) { later(); return; }
        auto key = [&](int code, Qt::KeyboardModifiers mods) {
            for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent ev(type,code,mods);
                QCoreApplication::sendEvent(window,&ev);
            }
        };
        if (!m_activationStage) {
            view->forceActiveFocus();
            key(Qt::Key_A,Qt::ControlModifier);
            ++m_activationStage; later(); return;
        }
        if (model->property("selectedCount").toInt()!=1000) { finishSmoke(671); return; }
        if (m_activationStage==1) {
            m_clickDeadline.start();
            key(Qt::Key_F10, Qt::ShiftModifier);
            ++m_activationStage;
            QTimer::singleShot(0,this,&SmokeProbe::check); return;
        }
        const auto frame = window->grabWindow();
        const auto elapsed = m_clickDeadline.nsecsElapsed();
        qInfo() << "Menu 1000, input through capture (ns)" << elapsed;
        if ((elapsed>50000000 && !qEnvironmentVariableIsSet("HICS_VISUAL_DIR")) || !menu->property("visible").toBool() || !frame.save(m_output)) {
            finishSmoke(672); return;
        }
        QStringList actions;
        QList<QQuickItem*> pending{window->contentItem()};
        while (!pending.isEmpty()) {
            auto *row = pending.takeFirst();
            pending.append(row->childItems());
            if (!row->isVisible() || !row->property("actionId").isValid()) continue;
            const auto code = row->property("actionId").toString();
            if (code.isEmpty()) continue;
            actions << code;
            if ((code=="copy" && row->property("shortcutLabel")!="Ctrl+C")
                || (!row->isEnabled() && row->property("disabledReason").toString().isEmpty())) {
                finishSmoke(673); return;
            }
        }
        qInfo() << "visible actions" << actions;
        finishSmoke(actions.contains("copy") && actions.contains("rename") && actions.contains("pasteAs") && !actions.contains("openWith") && actions.size()<=14 ? 0 : 674);
        return;
    }
