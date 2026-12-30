if (const int mode = qEnvironmentVariableIntValue("HICS_FM_TEST_NAVIGATION"); mode > 0) {
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* prefs = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    static int stage = 0;
    static QElapsedTimer clock;
    static QString home;
    static bool dispatch = false;
    static int level = 0;
    static bool seen = false;
    static QElapsedTimer hold;
    if (dispatch) return;
    QScopedValueRollback<bool> guard(dispatch, true);
    auto later = [this] { QTimer::singleShot(30,this,&SmokeProbe::check); };
    auto fail = [&](int code) {
        qWarning() << "navigation check" << mode << stage << level << code << model->property("location");
        window->grabWindow().save(m_output+".failure.png");
        finishSmoke(code);
    };
    if (!clock.isValid()) clock.start();
    if (clock.elapsed()>13000) { fail(971); return; }
    if (!view || !prefs || !prefs->property("ready").toBool() || model->property("busy").toBool()
        || model->property("refreshing").toBool() || view->property("switching").toBool()
        || model->property("count").toInt()<3) { later(); return; }
    auto find=[&](QString name)->QQuickItem* {
        QList<QQuickItem*> pending{window->contentItem()};
        while(!pending.isEmpty()) {
            auto* item=pending.takeFirst();
            if(!item->isVisible()) continue;
            if(item->objectName()==name) return item;
            pending.append(item->childItems());
        }
        return nullptr;
    };
    auto eval=[&](QString code) {
        QQmlExpression expr(qmlContext(root),root,code);
        auto result=expr.evaluate();
        if(expr.hasError()) qWarning()<<expr.error();
        return result;
    };
    auto key=[&](int code,Qt::KeyboardModifiers mods=Qt::ControlModifier) {
        for(auto type:{QEvent::KeyPress,QEvent::KeyRelease}) {
            QKeyEvent ev(type,code,mods); QCoreApplication::sendEvent(window,&ev);
        }
    };
    if(!stage) {
        // Wayland can finish the listing before the compositor grants keyboard
        // focus. Sending Ctrl+4 then loses the only shortcut of this probe.
        const bool treeMode = mode <= 2 || mode == 6;
        if (treeMode && (!window->isExposed() || !window->isActive())) {
            later();
            return;
        }
        view->forceActiveFocus();
        if (treeMode && (!view->hasActiveFocus() || !root->property("viewModeKeysEnabled").toBool())) {
            later();
            return;
        }
        home=model->property("location").toString();
        if(treeMode) key(Qt::Key_4);
        else key(Qt::Key_T);
        ++stage; later(); return;
    }
    if((mode<=2 || mode==6)) {
        auto *tree=find("treeViewport"), *area=find("fileDropTarget");
        if(!tree || (stage<3 && (!area || !area->isEnabled()))) {later();return;}
        if(home!=model->property("location").toString()) {fail(972);return;}
        if (mode == 2 && !level) {
            if (tree->property("count").toInt() == 3) {
                if (!tree->property("seeded").toBool()) {
                    tree->setProperty("seeded", true);
                    QMetaObject::invokeMethod(tree, "toggle", Q_ARG(QVariant, 0));
                }
                later();return;
            }
            level=1;
        }
        auto* mime=window->findChild<QMimeData*>("springMime");
        if(!mime) {
            mime=new QMimeData; mime->setParent(window); mime->setObjectName("springMime");
            mime->setUrls({QUrl::fromLocalFile(QDir::homePath()+"/file2.txt")});
        }
        const int delay=mode==1?600:mode==6?700:900;
        if(prefs->property("dragOpenFolderMs").toInt()!=delay) {fail(973);return;}
        auto* row=find("treeTwisty-"+QString::number(level));
        if(!row) {later();return;}
        auto pos=row->mapToScene(QPointF(row->width()/2,row->height()/2)).toPoint();
        if(stage==1) {
            if(level==(mode==2?1:0)) {
                QDragEnterEvent enter(pos,Qt::CopyAction,mime,Qt::LeftButton,Qt::ControlModifier);
                QCoreApplication::sendEvent(window,&enter);
            }
            QDragMoveEvent move(pos,Qt::CopyAction,mime,Qt::LeftButton,Qt::ControlModifier);
            QCoreApplication::sendEvent(window,&move);
            seen=false; hold.restart(); stage=2; later();return;
        }
        if(stage==2) {
            const auto part=tree->property("waitProgress").toDouble();
            if(part>.05 && part<.95 && find("folderHoldProgress")) {
                if(!seen && level==(mode==2?1:0)) window->grabWindow().save(m_output+".hold.png");
                seen=true;
            }
            if(tree->property("count").toInt()<4+level) {later();return;}
            const auto destination=area->property("destination").toString();
            const QString suffix=QStringList{"/folder","/folder/a","/folder/a/b"}.at(level);
            qInfo()<<"spring"<<level<<hold.elapsed()<<seen<<destination;
            if(!seen || hold.elapsed()<delay || hold.elapsed()>delay+1100 || !destination.endsWith(suffix)) {
                fail(974);return;
            }
            if(level<2) {++level;stage=1;later();return;}
            if(!window->grabWindow().save(m_output)) {fail(975);return;}
            if(mode!=2) {
                QDropEvent drop(pos,Qt::CopyAction,mime,Qt::LeftButton,Qt::ControlModifier);
                QCoreApplication::sendEvent(window,&drop);
                if(!drop.isAccepted()) {fail(976);return;}
            } else {
                key(Qt::Key_Escape,Qt::NoModifier);
                if(tree->property("count").toInt()!=4) {fail(977);return;}
                QDragLeaveEvent leave; QCoreApplication::sendEvent(window,&leave);
            }
            stage=3;later();return;
        }
        if(tree->property("count").toInt()!=(mode==2?4:3)) {later();return;}
        if(mode!=2 && (!QFileInfo::exists(QDir::homePath()+"/folder/a/b/file2.txt") || !root->property("transferJobsIdle").toBool())) {later();return;}
    } else {
        const auto count=eval("tabLocations.length").toInt();
        if(stage==1) {
            if(count!=2) {fail(978);return;}
            if(mode==3) {
                eval("middleTab(primaryFolder.location + '/folder',true); middleTab(primaryFolder.location,true); middleTab(primaryFolder.location + '/folder',true); activeTab=3");
            } else if(mode==4) {
                auto* first=find("locationTab0");
                auto* second=find("locationTab1");
                if(!first || !second) { later();return; }
                auto pt=second->mapToScene(second->boundingRect().center());
                auto dst=first->mapToScene(QPointF(first->width()/2,-40));
                auto mouse=[&](QEvent::Type type,QPointF at){
                    QMouseEvent ev(type,at,at,type==QEvent::MouseMove?Qt::NoButton:Qt::LeftButton,
                        type==QEvent::MouseButtonRelease?Qt::NoButton:Qt::LeftButton,Qt::NoModifier);
                    ev.setTimestamp(QDateTime::currentMSecsSinceEpoch());
                    QCoreApplication::sendEvent(window,&ev);
                };
                mouse(QEvent::MouseButtonPress,pt);
                mouse(QEvent::MouseMove,pt-QPointF(30,0));
                mouse(QEvent::MouseMove,dst);
                mouse(QEvent::MouseButtonRelease,dst);
            } else {
                eval("vimMode=true; for(let i=0;i<132;++i) activeFileView.moveCursor(i%3,Qt.NoModifier)");
                if(eval("trail(activeTab).items.length").toInt()!=128) {fail(979);return;}
                key(Qt::Key_O);
            }
            ++stage;later();return;
        }
        if(mode==3 && stage==2) {
            auto* item=find("locationTab2");
            if(!item) {later();return;}
            auto pt=item->mapToScene(item->boundingRect().center());
            for(auto type:{QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                QMouseEvent ev(type,pt,pt,Qt::RightButton,type==QEvent::MouseButtonPress?Qt::RightButton:Qt::NoButton,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&ev);
            }
            ++stage;later();return;
        }
        if(mode==3 && (!find("duplicateLocationTab") || !eval("tabMenu.opened").toBool())) {later();return;}
        if(!window->grabWindow().save(m_output)) {fail(980);return;}
        if(mode==3) key(Qt::Key_Escape,Qt::NoModifier);
        if(mode==3) {
            if(count!=5 || !eval("arrangeTabs('move',2,3); arrangeTabs('left',2); tabLocations.length===3 && tabLocations[0]===primaryFolder.location && tabLocations[1].endsWith('/folder')").toBool()) {
                fail(981);return;
            }
            eval("arrangeTabs('right',0); arrangeTabs('duplicate',0)");
            if(eval("tabLocations.length").toInt()!=2) {fail(982);return;}
        } else if(mode==4) {
            if(count!=2 || root->property("activeTab").toInt()!=0 || !find("tabDragExplanation")) {fail(983);return;}
        } else {
            if(view->property("currentIndex").toInt()!=1) {fail(984);return;}
            key(Qt::Key_I);
            if(eval("trail(activeTab).at").toInt()!=127 || eval("trail(0).items.length").toInt()!=0) {fail(985);return;}
            root->setProperty("vimMode",false);
            key(Qt::Key_W);
            if(eval("tabLocations.length").toInt()!=1) {fail(986);return;}
            struct CloseCheck : QObject {
                bool closing=false;
                bool eventFilter(QObject*,QEvent* e) override {
                    if(e->type()!=QEvent::Close) return false;
                    closing=true; e->ignore(); return true;
                }
            } checkClose;
            window->installEventFilter(&checkClose);
            key(Qt::Key_W);
            window->removeEventFilter(&checkClose);
            if(!checkClose.closing) {fail(987);return;}
        }
    }
    qInfo()<<"PASS navigation fixture"<<mode;
    finishSmoke(0);return;
}
