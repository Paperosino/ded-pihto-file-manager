    if (const int mode=qEnvironmentVariableIntValue("HICS_FM_TEST_DROP"); mode>0) {
        auto later=[this]{ QTimer::singleShot(35,this,&SmokeProbe::check); };
        const bool place=mode==6, crumb=mode==5;
        auto *view=root->findChild<QQuickItem*>("folderView");
        if (!view || (m_activationStage<3 && model->property("count").toInt()<3) || model->property("busy").toBool()
            || model->property("refreshing").toBool() || view->property("switching").toBool()) { later(); return; }
        const QString name=crumb?"crumbDrop-1":place?"placeDrop-fixture-drop":"fileDropTarget";
        auto find=[&](const QString& wanted) -> QQuickItem* {
            QList<QQuickItem*> pending{window->contentItem()};
            while(!pending.isEmpty()) {
                auto *item=pending.takeFirst();
                if(!item->isVisible()) continue;
                if(item->objectName()==wanted) return item;
                pending.append(item->childItems());
            }
            return nullptr;
        };
        auto *area=find(name);
        auto fail=[&](int code) {
            qWarning()<<"drop failure"<<mode<<m_activationStage<<name<<area
                      <<(area?area->property("reason"):QVariant())<<(area?area->property("mode"):QVariant())
                      <<(area?area->property("lastReason"):QVariant())<<root->property("lastDropGate");
            window->grabWindow().save(m_output+".failure.png"); finishSmoke(code);
        };
        if(!m_activationStage) {
            if(place) {
                auto *list=find("placesList");
                if(!list || !area) { later(); return; }
                QMetaObject::invokeMethod(list,"positionViewAtEnd");
            }
            m_clickDeadline.start(); ++m_activationStage; later(); return;
        }
        if(m_clickDeadline.elapsed()>4500) { fail(711); return; }
        if(!area) { later(); return; }
        const QString home=QDir::homePath();
        const QString src=(place||crumb)?home+"/file2.txt":home+"/folder/drop.txt";
        const QString dst=place?home+"/folder/file2.txt":crumb?QFileInfo(home).absolutePath()+"/file2.txt":home+"/drop.txt";
        auto *mime=window->findChild<QMimeData*>("dropFixture");
        if(!mime) {
            mime=new QMimeData; mime->setParent(window); mime->setObjectName("dropFixture");
            mime->setUrls({QUrl::fromLocalFile(src)});
            if(mode==10) mime->setData("x-special/gnome-copied-files","cut\n"+QUrl::fromLocalFile(src).toEncoded()+"\n");
            if(mode==4) mime->setData("application/x-kde-cutselection","1");
        }
        const Qt::DropActions actions=mode==7?Qt::CopyAction:(Qt::CopyAction|Qt::MoveAction|Qt::LinkAction);
        const Qt::KeyboardModifiers mods=mode==1?Qt::ControlModifier:mode==2||mode==7?Qt::ShiftModifier:
            mode==3?(Qt::ControlModifier|Qt::ShiftModifier):Qt::NoModifier;
        const auto pos=area->mapToScene(QPointF(area->width()/2,area->height()/2)).toPoint();
        if(m_activationStage==1) {
            if(mode==9) {
                auto *job=root->findChild<QObject*>("copyJob");
                if(!job || !job->setProperty("busy",true) || root->property("transferJobsIdle").toBool()) {
                    fail(715); return;
                }
            }
            QDragEnterEvent enter(pos,actions,mime,Qt::LeftButton,mode==3 ? Qt::ControlModifier : mods);
            QCoreApplication::sendEvent(window,&enter);
            QDragMoveEvent move(pos,actions,mime,Qt::LeftButton,mods);
            QCoreApplication::sendEvent(window,&move);
            ++m_activationStage; later(); return;
        }
        const bool moving=mode==2 || mode==4 || mode==10 || crumb || place || mode==9;
        if(m_activationStage==2) {
            if(area->property("pending").toBool()) { later(); return; }
            const auto effect=area->property("mode").toString();
            auto *badge=find("dropEffectBadge");
            auto *emblem=find("dropEffectEmblem");
            if (!emblem || !emblem->parentItem() || emblem->parentItem()==area
                || emblem->width()!=16 || emblem->height()!=16 || emblem->scale()!=1
                || !emblem->mapRectToScene(emblem->boundingRect()).size().isValid()) { fail(719); return; }
            if(mode==8) {
                if(!badge || !area->property("effectLabel").toString().startsWith("⊘")
                   || area->property("reason").toString().isEmpty() || !window->grabWindow().save(m_output)) {
                    fail(716); return;
                }
                QDropEvent rejected(pos,actions,mime,Qt::LeftButton,mods);
                QCoreApplication::sendEvent(window,&rejected);
                if(rejected.isAccepted() || QFileInfo::exists(dst) || !QFileInfo::exists(src)
                    || !root->property("pasteLocation").toString().isEmpty()) { fail(717); return; }
                finishSmoke(0); return;
            }
            if(!badge || badge->scale()!=1 || !area->property("containsDrag").toBool()
                || effect!=(moving?"move":mode==3?"link":"copy") || area->property("capture").toString().isEmpty()
                || !window->grabWindow().save(m_output)) { fail(712); return; }
            QDropEvent drop(pos,actions,mime,Qt::LeftButton,mods);
            QCoreApplication::sendEvent(window,&drop);
            if(!drop.isAccepted()) { fail(713); return; }
            if(mode==9) {
                auto *job=root->findChild<QObject*>("copyJob");
                auto *cancel=find("cancelQueuedDrops");
                if(!job->property("busy").toBool() || !cancel || QFileInfo::exists(dst)) { fail(718); return; }
                job->setProperty("busy",false);
            }
            ++m_activationStage; later(); return;
        }
        if(!QFileInfo::exists(dst) || !root->property("transferJobsIdle").toBool()) { later(); return; }
        QFile file(dst);
        if(!file.open(QIODevice::ReadOnly) || file.readAll()!="second file" || QFileInfo::exists(src)==moving
           || QFileInfo(dst).isSymLink()!=(mode==3) || (mode==3 && QFileInfo(dst).symLinkTarget()!=src)) {
            fail(714); return;
        }
        if (mode == 1 || mode == 3) {
            auto *job = root->findChild<QObject*>("copyJob");
            if (!job) { fail(720); return; }
            const auto snapshot = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            const auto summary = QJsonDocument::fromJson(job->property("reportSummary").toString().toUtf8()).object();
            const auto rows = snapshot["rows"].toArray();
            const bool link = QFileInfo(dst).isSymLink();
            if (snapshot["symbolicLinks"] != QJsonValue(link) || summary["symbolicLinks"] != QJsonValue(link)
                || summary["hardlinks"].toBool() || summary["copied"].toInt() != 1 || rows.size() != 1
                || rows.first().toObject()["status"].toString() != "ok") { fail(721); return; }
            const auto detail = rows.first().toObject()["detail"].toString();
            if (detail.isEmpty() || (QLocale().language() == QLocale::Russian &&
                detail != (link ? QStringLiteral("Символическая ссылка создана") : QStringLiteral("Скопировано")))) {
                fail(722); return;
            }
        }
        qInfo()<<"PASS actual Qt drop"<<mode<<name;
        finishSmoke(0); return;
    }
