        if (qEnvironmentVariableIntValue("HICS_FM_TEST_ACTIONS")==1) {
            QTimer::singleShot(40,this,&SmokeProbe::check);
            auto* surface=root->findChild<QObject*>("extensionDialog");
            auto find=[&](QString name) {
                std::function<QQuickItem*(QQuickItem*)> walk=[&](QQuickItem* item)->QQuickItem* {
                    if(item->objectName()==name && item->isVisible()) return item;
                    for(auto* child:item->childItems()) if(auto* hit=walk(child)) return hit;
                    return nullptr;
                };
                return walk(window->contentItem());
            };
            auto press=[&](QQuickItem* button){
                const auto point=button->mapToScene(QPointF(button->width()/2,button->height()/2));
                ++m_propertiesStage;
                for(auto type:{QEvent::MouseButtonPress,QEvent::MouseButtonRelease}){
                    QMouseEvent event(type,point,point,Qt::LeftButton,type==QEvent::MouseButtonPress?Qt::LeftButton:Qt::NoButton,Qt::NoModifier);
                    QCoreApplication::sendEvent(window,&event);
                }
            };
            auto* open=find("showExtensions");
            auto* first=find("runExtension0");
            auto* second=find("runExtension1");
            const auto response=metadata->property("extensionResult").toString();
            const auto busy=metadata->property("extensionBusy").toBool();
            if(m_propertiesStage==1 && open && open->isEnabled()){press(open);return;}
            if(!surface || !surface->property("opened").toBool()) return;
            if(m_propertiesStage==2 && !busy && first && second){
                if(first->width()<=0 || second->width()<=0 || second->mapToScene(QPointF()).y()<=first->mapToScene(QPointF()).y()) return;
                if(!metadata->property("extensions").toString().contains("unsupported api_version")
                   || !window->grabWindow().save(m_output+".actions.png")){finishSmoke(921);return;}
                press(first);return;
            }
            if(m_propertiesStage==3 && !busy && second && response.contains("file2.txt")){
                auto* view=find("extensionViewport");
                if(!view) return;
                if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1){
                    if(!second->hasActiveFocus()){
                        second->forceActiveFocus(Qt::TabFocusReason);
                        return;
                    }
                    const auto top=second->mapToItem(view,QPointF()).y();
                    if(top<0 || top+second->height()>view->height()+1) return;
                    ++m_propertiesStage;
                    for(auto type:{QEvent::KeyPress,QEvent::KeyRelease}){
                        QKeyEvent key(type,Qt::Key_Space,Qt::NoModifier," ");
                        QCoreApplication::sendEvent(window,&key);
                    }
                    return;
                }
                press(second);return;
            }
            if(m_propertiesStage==4 && busy){
                auto* close=find("extensionsClose");
                if(!close)return;
                close->forceActiveFocus();
                ++m_propertiesStage;
                QKeyEvent key(QEvent::KeyPress,Qt::Key_Tab,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&key);
                return;
            }
            if(m_propertiesStage==5 && busy && find("extensionStatus")
               && window->activeFocusItem()==find("extensionStatus")){
                ++m_propertiesStage;return;
            }
            if(m_propertiesStage==6 && !busy && response=="timeout"){++m_propertiesStage;return;}
            if(m_propertiesStage==7){
                if(!window->grabWindow().save(m_output)){finishSmoke(922);return;}
                std::fprintf(stderr,"PASS extensions selection, focus during timeout and recovery\n");
                finishSmoke(0);
            }
            return;
        }
