    if (qEnvironmentVariableIntValue("HICS_FM_TEST_HANDLERS")==1) {
        auto* activation=root->findChild<QObject*>("fileActivation");
        auto* folder=root->findChild<QQuickItem*>("folderView");
        if(!activation || !folder){finishSmoke(931);return;}
        QTimer::singleShot(60,this,&SmokeProbe::check);
        auto key=[&](int code,Qt::KeyboardModifiers mods=Qt::NoModifier){
            for(auto type:{QEvent::KeyPress,QEvent::KeyRelease}){
                QKeyEvent event(type,code,mods);
                QCoreApplication::sendEvent(window,&event);
            }
        };
        auto find=[&](const QString& name){
            std::function<QQuickItem*(QQuickItem*)> walk=[&](QQuickItem* item)->QQuickItem* {
                if(item->objectName()==name && item->isVisible()) return item;
                for(auto* child:item->childItems()) if(auto* hit=walk(child)) return hit;
                return nullptr;
            };
            return walk(window->contentItem());
        };
        const auto route=qEnvironmentVariable("HICS_FM_TEST_ROUTE");
        auto click=[&](QQuickItem* item,Qt::MouseButton button=Qt::LeftButton){
            const auto pt=item->mapToScene(QPointF(item->width()/2,item->height()/2));
            for(auto type:{QEvent::MouseButtonPress,QEvent::MouseButtonRelease}){
                QMouseEvent ev(type,pt,pt,button,type==QEvent::MouseButtonPress?button:Qt::NoButton,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&ev);
            }
        };
        if(m_activationStage==0){
            ++m_activationStage;
            folder->forceActiveFocus();
            key(Qt::Key_Home); key(Qt::Key_Down);
            return;
        }
        if(m_activationStage==1){
            ++m_activationStage;
            if(route=="PREVIEW"){ key(Qt::Key_Space);m_activationStage=5;return; }
            if(route=="NATIVE"){
                if(!window->grabWindow().save(m_output)){finishSmoke(934);return;}
                key(Qt::Key_Return);m_activationStage=4;return;
            }
            key(Qt::Key_O,Qt::ControlModifier|Qt::ShiftModifier);
            return;
        }
        if(!activation->property("preparationError").toString().isEmpty() ||
           activation->property("associationFailed").toBool()){finishSmoke(932);return;}
        const QString apps=activation->property("applications").toString();
        if(m_activationStage==5){
            auto* view=root->findChild<QObject*>("quickView");
            if(!view || !view->property("opened").toBool())return;
            if(!window->grabWindow().save(m_output)){finishSmoke(934);return;}
            key(Qt::Key_Return);m_activationStage=4;return;
        }
        if(m_activationStage==6){
            auto* action=find("desktopAction-0");
            if(!action || action->width()<=0)return;
            auto* owner=find("handler-qa-viewer.desktop");
            if(!owner || !owner->mapRectToScene(owner->boundingRect()).adjusted(-10,-100,10,100).contains(action->mapToScene(action->boundingRect().center()))){finishSmoke(937);return;}
            if(action->property("text").toString()!="Inspect" || !window->grabWindow().save(m_output)){finishSmoke(935);return;}
            click(action);m_activationStage=4;return;
        }
        if(m_activationStage==2){
            auto* remember=find("rememberHandler");
            if(!remember || !find("handler-qa-terminal.desktop") || !find("otherHandler")) return;
            const auto first=QJsonDocument::fromJson(apps.toUtf8()).object()["rows"].toArray().first().toObject();
            const bool fallback=qEnvironmentVariableIntValue("HICS_FM_TEST_FALLBACK")==1;
            if(first["id"].toString()!=(fallback ? "qa-terminal.desktop":"qa-viewer.desktop")
                || apps.contains("qa-unsafe") || apps.contains("qa-missing") || apps.contains("qa-wrong") || apps.contains("qa-removed")
                || !apps.contains("qa-viewer.desktop") || !apps.contains("text/plain")
                || !first["defaultApp"].toBool()){
                qWarning()<<apps;finishSmoke(933);return;
            }
            ++m_activationStage;
            if(route=="ACTION"){
                auto* viewer=find("handler-qa-viewer.desktop");
                if(!viewer){finishSmoke(936);return;}
                click(viewer,Qt::RightButton);m_activationStage=6;return;
            }
            click(remember);
            return;
        }
        if(m_activationStage==3){
            auto* remember=find("rememberHandler");
            auto* terminal=find("handler-qa-terminal.desktop");
            if(!terminal || !remember || !remember->property("checked").toBool())return;
            if(!window->grabWindow().save(m_output)){finishSmoke(934);return;}
            ++m_activationStage;
            click(terminal);
            return;
        }
        if(m_activationStage==4 && !activation->property("preparing").toBool() && apps.isEmpty()
            && QFile::exists(qEnvironmentVariable("HICS_FM_HANDLER_RECEIPT"))){
            std::fprintf(stderr,"PASS handler selection and launch\n");
            finishSmoke(0);
        }
        return;
    }
