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
        if (state["list"].toBool() && !QFile::exists(m_output) && !window->grabWindow().save(m_output)) { finishSmoke(602); return; }
        QSaveFile snapshot(m_output+".state");
        if(!snapshot.open(QIODevice::WriteOnly) || snapshot.write(QJsonDocument(state).toJson())<0 || !snapshot.commit()) {
            finishSmoke(603); return;
        }
        QTimer::singleShot(40,this,&SmokeProbe::check);
        return;
    }
