    if (qEnvironmentVariableIntValue("HICS_FM_TEST_MANAGER") == 1) {
        auto *router=root->findChild<QObject*>("desktopRouter");
        auto *details=root->findChild<QObject*>("propertiesDialog");
        if (!router || !details) { finishSmoke(601); return; }
        if (QFile::exists(m_output+".done")) { finishSmoke(0); return; }
        for(const auto &[suffix,code] : {std::pair{".enter",Qt::Key_Return},{".escape",Qt::Key_Escape},{".next",Qt::Key_Tab}}) {
            if(!QFile::remove(m_output+suffix)) continue;
            if(code==Qt::Key_Escape) {
                auto *storage=root->findChild<QObject*>("storageDialog");
                if(storage && storage->property("visible").toBool()) {
                    QMetaObject::invokeMethod(storage,"close");
                    continue;
                }
            }
            for(auto type : {QEvent::KeyPress,QEvent::KeyRelease}) {
                QKeyEvent key(type,code,code==Qt::Key_Tab ? Qt::ControlModifier : Qt::NoModifier);
                QCoreApplication::sendEvent(window,&key);
            }
        }
        auto tabs=root->property("tabLocations");
        if(tabs.canConvert<QJSValue>()) tabs=tabs.value<QJSValue>().toVariant();
        QString selected;
        QMetaObject::invokeMethod(model,"selectedUrisJson",Q_RETURN_ARG(QString,selected));
        QJsonObject state{
            {"tabs",QJsonValue::fromVariant(tabs)},{"selected",QJsonDocument::fromJson(selected.toUtf8()).array()},
            {"location",model->property("location").toString()},{"busy",model->property("busy").toBool()},
            {"serial",router->property("completed").toInt()},{"notice",router->property("notice").toString()},
            {"list",router->property("opened").toBool()},{"details",details->property("opened").toBool()},
            {"activeTab",root->property("activeTab").toInt()},{"windows",QGuiApplication::topLevelWindows().size()==1},
            {"storage",root->findChild<QObject*>("storageDialog") && root->findChild<QObject*>("storageDialog")->property("visible").toBool()}
        };
        if (auto *list = root->findChild<QQuickItem*>("remoteList"); list && list->isVisible()) {
            QJsonArray selectedRemote;
            bool downloadVisible = false;
            auto *content = list->property("contentItem").value<QQuickItem*>();
            if (content) for (auto *row : content->childItems()) {
                if (auto *button = row->findChild<QQuickItem*>("downloadRemote-0"))
                    downloadVisible = button->isVisible() && button->isEnabled();
                if (!row->property("revealed").toBool() || !row->isVisible()) continue;
                auto *bg = row->property("background").value<QQuickItem*>();
                if (!bg || !bg->isVisible()) continue;
                auto *name = row->findChild<QQuickItem*>("remoteRowName");
                auto *accessible = QAccessible::queryAccessibleInterface(row);
                if (name && name->isVisible() && accessible && accessible->state().selected)
                    selectedRemote.append(name->property("text").toString());
            }
            auto *missing = root->findChild<QQuickItem*>("remoteMissingItems");
            state["remoteMissing"] = missing && missing->isVisible();
            state["remoteSelected"] = selectedRemote;
            state["downloadVisible"] = downloadVisible;
            state["remoteCurrent"] = list->property("currentIndex").toInt();
            state["remoteCount"] = list->property("count").toInt();
            if (!selectedRemote.isEmpty() && QFile::exists(m_output+".capture") &&
                window->grabWindow().save(m_output+".remote.png")) QFile::remove(m_output+".capture");
        }
        if (auto *storage = root->findChild<QObject*>("storageModel"))
            state["storageIssue"] = storage->property("failure").toString().section(':',0,0);
        if (state["list"].toBool() && !QFile::exists(m_output) && !window->grabWindow().save(m_output)) { finishSmoke(602); return; }
        QSaveFile snapshot(m_output+".state");
        if(!snapshot.open(QIODevice::WriteOnly) || snapshot.write(QJsonDocument(state).toJson())<0 || !snapshot.commit()) {
            finishSmoke(603); return;
        }
        QTimer::singleShot(40,this,&SmokeProbe::check);
        return;
    }
