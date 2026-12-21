// The fixture has an implicit directory without a timestamp and two dated siblings.
if (qEnvironmentVariableIsSet("HICS_FM_TEST_ARCHIVE_FOLDER")) {
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* rows = qobject_cast<QAbstractItemModel*>(model);
    auto next = [this] { QTimer::singleShot(20, this, SLOT(check())); };
    const auto location = model->property("location").toString();
    const auto fail = [&] {
        qWarning() << "archive probe" << m_archiveStage << location << model->property("count")
                   << model->property("error") << model->property("volumeReadOnly");
        finishSmoke(844);
    };
    if (!model->property("error").toString().isEmpty()) { fail(); return; }
    if (!view || !rows || !window->isExposed() || model->property("busy").toBool()
            || model->property("sorting").toBool() || !rows->rowCount()) { next(); return; }
    const auto data = [&](int row, const char* role) {
        return rows->data(rows->index(row,0), rows->roleNames().key(role,-1));
    };
    const auto find = [&](QString suffix) {
        for(int i=0;i<rows->rowCount();++i)
            if (data(i,"entryUri").toString().endsWith(suffix)) return i;
        return -1;
    };
    const auto activate = [&](int row) {
        view->setProperty("currentIndex",row);
        view->forceActiveFocus();
        QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);
        QCoreApplication::sendEvent(window,&enter);
        QKeyEvent release(QEvent::KeyRelease,Qt::Key_Return,Qt::NoModifier);
        QCoreApplication::sendEvent(window,&release);
    };
    const bool archive=location.startsWith("archive://");
    switch(m_archiveStage) {
    case 0:
        if(find("/sample.tar")<0) { next(); return; }
        activate(find("/sample.tar")); break;
    case 1: {
        auto* notice=root->findChild<QQuickItem*>("volumeReadOnlyNotice");
        if(!archive || !notice || !notice->isVisible() || !model->property("volumeReadOnly").toBool()
          || rows->rowCount()!=3 || find("/docs")!=0 || data(0,"modifiedAvailable").toBool()
          || !data(1,"modifiedAvailable").toBool()) { fail(); return; }
        auto* create = root->findChild<QQuickItem*>("newFolderButton");
        if (!create || create->isEnabled() || view->property("selectionController").value<QObject*>()!=model){fail();return;}
        if(!window->grabWindow().save(m_output+".archive.png")) {fail();return;}
        QMetaObject::invokeMethod(model,"sortBy",Q_ARG(int,0),Q_ARG(bool,true));
        break;
    }
    case 2:
        if(find("/z.txt")!=1 || find("/a.txt")!=2) {fail();return;}
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,0),Q_ARG(int,0));
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,2),Q_ARG(int,2));
        if(!data(1,"isSelected").toBool() || model->property("selectedCount").toInt()!=3){fail();return;}
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,0),Q_ARG(int,0));
        activate(0); break;
    case 3: {
        QString parent,labels;
        QMetaObject::invokeMethod(model,"ancestorLocation",Q_RETURN_ARG(QString,parent),Q_ARG(QString,location),Q_ARG(int,1));
        QMetaObject::invokeMethod(model,"crumbLabels",Q_RETURN_ARG(QString,labels),Q_ARG(QString,location));
        if(find("/docs/item.txt")!=0 || !parent.endsWith("sample.tar!/") || !labels.contains("docs")){fail();return;}
        QMetaObject::invokeMethod(model,"goBack"); break;
    }
    case 4:
        if(!archive || find("/docs")!=0){fail();return;}
        QMetaObject::invokeMethod(model,"goForward"); break;
    case 5:
        if(find("/docs/item.txt")!=0){fail();return;}
        QMetaObject::invokeMethod(model,"goUp"); break;
    case 6:
        if(!archive || find("/docs")!=0){fail();return;}
        QMetaObject::invokeMethod(model,"setFilter",Q_ARG(QString,QStringLiteral("txt")),Q_ARG(int,0),Q_ARG(bool,false));
        break;
    case 7: {
        if(rows->rowCount()!=2){fail();return;}
        int matches=0;
        const auto inspect=[&](auto&& self,QQuickItem* item)->void {
            if(!item->isVisible())return;
            if(item->objectName()=="cutVisualName" && item->property("text").toString().contains("<u><b>txt</b></u>"))++matches;
            for(auto* child:item->childItems())self(self,child);
        };
        inspect(inspect,view);
        if(matches!=2 || !window->grabWindow().save(m_output)){fail();return;}

        qInfo()<<"PASS archive folder navigation and read-only state";
        finishSmoke(0);return;
    }
    default:fail();return;
    }
    ++m_archiveStage;
    next();return;
}
