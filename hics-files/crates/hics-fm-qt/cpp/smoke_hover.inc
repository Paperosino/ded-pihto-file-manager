    if (const int mode = qEnvironmentVariableIntValue("HICS_FM_TEST_HOVER"); mode > 0) {
        auto *view = root->findChild<QQuickItem*>("folderView");
        auto *prefs = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
        auto *props = root->findChild<QObject*>("propertiesDialog");
        auto *quick = root->findChild<QObject*>("quickView");
        auto later=[this] { QTimer::singleShot(40,this,&SmokeProbe::check); };
        if(!view || !prefs || !props || !quick) { finishSmoke(670); return; }
        // The entire probe (including a text preview) must avoid media-device setup.
        auto *mediaLoader = root->findChild<QObject*>("quickViewMediaLoader");
        if (!mediaLoader || mediaLoader->property("active").toBool()
            || root->findChild<QObject*>("quickViewMedia")
            || root->findChild<QObject*>("quickViewAudioOutput")) {
            qWarning("unexpected multimedia initialization in non-media preview");
            finishSmoke(670);
            return;
        }
        if(!prefs->property("ready").toBool() || model->property("busy").toBool()
            || model->property("count").toInt()!=3) { later(); return; }
        auto find=[&](QString name) {
            std::function<QQuickItem*(QQuickItem*)> walk=[&](QQuickItem* item)->QQuickItem* {
                if(!item->isVisible()) return nullptr;
                if(item->objectName()==name || (name.startsWith("/") && item->property("entryUri").toString().endsWith(name)
                    && item->property("toolsReady").isValid())) return item;
                for(auto* child:item->childItems()) if(auto* hit=walk(child)) return hit;
                return nullptr;
            };
            return walk(window->contentItem());
        };
        auto *file=find("/file2.txt"), *other=find("/file10.txt"), *dir=find("/folder");
        if(!file || !other || !dir || file->height()<10) {later();return;}
        auto send=[&](QQuickItem *item,Qt::MouseButton button=Qt::NoButton, qreal x=92) {
            const auto pt=item->mapToScene(QPointF(x<0?item->width()/2:x,item->height()/2));
            for(auto type:{QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                const auto b=type==QEvent::MouseMove?Qt::NoButton:button;
                QMouseEvent ev(type,pt,pt,b,type==QEvent::MouseButtonPress?b:Qt::NoButton,Qt::NoModifier);
                ev.setTimestamp(QDateTime::currentMSecsSinceEpoch());
                QCoreApplication::sendEvent(window,&ev);
                if(button==Qt::NoButton) break;
            }
        };
        auto key=[&](int code,Qt::KeyboardModifiers mods=Qt::NoModifier){
            for(auto type:{QEvent::KeyPress,QEvent::KeyRelease}){
                QKeyEvent ev(type,code,mods); QCoreApplication::sendEvent(window,&ev);
            }
        };
        auto tabs=[&] {
            auto values=root->property("tabLocations");
            if(values.canConvert<QJSValue>()) values=values.value<QJSValue>().toVariant();
            return values.toList();
        };
        auto selected=[&] {
            QString text;
            QMetaObject::invokeMethod(model,"selectedUrisJson",Q_RETURN_ARG(QString,text));
            return QJsonDocument::fromJson(text.toUtf8()).array();
        };
        auto fail=[&](int code) {qWarning("hover check=%d stage=%d tabs=%d selected=%d",code,m_activationStage,int(tabs().size()),int(selected().size()));finishSmoke(code);};
        auto advance=[&] { ++m_activationStage; m_clickDeadline.start(); later(); };
        if(m_activationStage==0){
            if(prefs->property("hoverPreview").toBool()!=(mode==2)){fail(671);return;}
            view->forceActiveFocus();
            key(Qt::Key_Home); key(Qt::Key_Down);
            send(other); advance();return;
        }
        const auto elapsed=m_clickDeadline.elapsed();
        if(elapsed>3500) {fail(672);return;}
        if(m_activationStage==1){
            if(elapsed<200) { if(find("hoverStrip")){fail(673);return;} send(other,Qt::NoButton,110+elapsed/3);later();return; }
            if(elapsed<425 && find("hoverStrip")){fail(674);return;}
            if(elapsed<1000){later();return;}
            if(!find("hoverStrip") || other->property("peek").toBool()!=(mode==2)) {
                qWarning()<<"hover state"<<other->property("toolsReady")<<other->property("canHover")<<other->property("peek")<<other->property("suspended");
                fail(675);return;
            }
            if(mode==2){
                if(selected().size()!=1 || !selected().at(0).toString().endsWith("/file2.txt")){fail(690);return;}
                if(!window->grabWindow().save(m_output)){fail(676);return;}
                key(Qt::Key_Escape);advance();return;
            }
            const auto selection=selected();
            if(selection.size()!=1 || !selection.at(0).toString().endsWith("/file2.txt")){fail(677);return;}
            auto* tip=other->findChild<QObject*>("entryMetadataTip");
            if(!tip || !tip->property("opened").toBool()){fail(678);return;}
            auto *anchor=tip->property("parent").value<QQuickItem*>();
            if(!anchor) {fail(679);return;}
            auto top=anchor->mapToScene(QPointF(0,tip->property("y").toReal())).y();
            auto rowTop=other->mapToScene(QPointF()).y();
            if(top<rowTop+other->height()-1 && top+tip->property("height").toReal()>rowTop+1){fail(680);return;}
            for(const auto *name:{"hoverProperties","hoverOpenWith","hoverMore"}){
                auto *action=find(name);
                if(!action || action->width()<24 || action->height()<24 ||
                   action->mapToItem(other,QPointF()).x()<116){fail(681);return;}
            }
            if(!window->grabWindow().save(m_output)){fail(682);return;}
            send(find("hoverProperties"),Qt::LeftButton,-1);advance();return;
        }
        if(mode==2) {
            if(other->property("peek").toBool() || selected().size()!=1 ||
                !selected().at(0).toString().endsWith("/file2.txt")){fail(683);return;}
            finishSmoke(0);return;
        }
        if(m_activationStage==2){
            if(!props->property("opened").toBool()){later();return;}
            if(selected().size()!=1 || !selected().at(0).toString().endsWith("/file2.txt")){fail(684);return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==3){
            if(props->property("visible").toBool()){later();return;}
            send(file,Qt::MiddleButton);advance();return;
        }
        if(m_activationStage==4){
            if(!quick->property("opened").toBool()){later();return;}
            if(tabs().size()!=2 || !quick->property("entryUri").toString().endsWith("/file2.txt") ||
               !quick->property("bodyText").toString().contains("second file")){later();return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==5){
            if(tabs().size()!=1){later();return;}
            send(dir,Qt::MiddleButton);advance();return;
        }
        if(m_activationStage==6){
            if(tabs().size()!=2 || !tabs().last().toString().endsWith("/folder") ||
                root->property("activeTab").toInt()!=0 || selected().size()!=1 || model->property("count").toInt()!=3){fail(685);return;}
            send(file,Qt::LeftButton);
            key(Qt::Key_A,Qt::ControlModifier);advance();return;
        }
        if(m_activationStage==7){
            if(elapsed<720){later();return;}
            if(selected().size()!=3){fail(686);return;}
            send(file,Qt::LeftButton);advance();return;
        }
        if(m_activationStage==8){
            if(view->property("renamingEntry").toBool() || view->property("newFolderEditing").toBool()){fail(687);return;}
            if(elapsed<720){later();return;}
            send(file,Qt::LeftButton);advance();return;
        }
        if(m_activationStage==9){
            if(!view->property("renamingEntry").toBool()){later();return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==10 || m_activationStage==13){
            if(view->property("newFolderEditing").toBool() || view->property("externalModalOpen").toBool()){later();return;}
            send(dir); send(other);advance();return;
        }
        if(m_activationStage==11 || m_activationStage==14){
            auto* action=find(m_activationStage==11?"hoverMore":"hoverOpenWith");
            if(!action || elapsed<470){later();return;}
            send(action,Qt::LeftButton,-1);advance();return;
        }
        if(m_activationStage==12){
            auto* menu=root->findChild<QObject*>("hoverActions");
            if(!menu || !menu->property("opened").toBool()){later();return;}
            if(!menu->property("uri").toString().endsWith("/file10.txt") || selected().size()!=1 ||
                !selected().at(0).toString().endsWith("/file2.txt")){fail(688);return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==15){
            if(!find("rememberHandler")){later();return;}
            if(selected().size()!=1 || !selected().at(0).toString().endsWith("/file2.txt")){fail(689);return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==16){
            if(view->property("externalModalOpen").toBool()){later();return;}
            view->forceActiveFocus();
            key(Qt::Key_Return,Qt::AltModifier);advance();return;
        }
        if(m_activationStage==17){
            if(!props->property("opened").toBool()){later();return;}
            key(Qt::Key_Escape);advance();return;
        }
        if(m_activationStage==18){
            if(props->property("visible").toBool()){later();return;}
            view->forceActiveFocus();
            key(Qt::Key_F10,Qt::ShiftModifier);advance();return;
        }
        if(!view->property("contextMenuVisible").toBool()){later();return;}
        key(Qt::Key_Escape);
        finishSmoke(0);return;
    }
