// Exercise both native entry points. Check independently in Python that the
// bytes moved exactly once and multi-file undo restores every entry.
if (mode.startsWith("move-") || mode.startsWith("cut-")) {
    if (step==0 && !m->property("totalCount").toInt()) return;
    const bool cut = mode.startsWith("cut-");
    const bool multi = mode.contains("multi");
    const bool redo = mode.endsWith("redo");
    const bool undo = mode.endsWith("undo") || redo;
    auto *paste = find("pasteJob");
    auto *batch = find("batchRenameModel");
    check(paste && batch);
    const auto destination = QUrl::fromLocalFile(home+"/C").toString();
    auto enter = [&](const QString &folder) {
        check(QMetaObject::invokeMethod(m,"openDirectory",Q_ARG(QString,folder)));
    };
    switch (step) {
    case 0:
        if (!w->property("fontsReady").toBool()) return;
        enter(home+"/A");
        break;
    case 1:
        if (path != home+"/A" || m->property("totalCount").toInt()!=2) return;
        if (cut) {
            check(QMetaObject::invokeMethod(paste,"begin",Q_ARG(QString,destination)));
        } else {
            QString sources;
            const QString rows = multi ? "[0,1]" : "[0]";
            check(QMetaObject::invokeMethod(m,"sourcesSnapshotForRows",Q_RETURN_ARG(QString,sources),Q_ARG(QString,rows)));
            check(QMetaObject::invokeMethod(m,"moveSourcesTo",Q_ARG(QString,sources),Q_ARG(QString,destination)));
        }
        break;
    case 2:
        if (cut) {
            if (!paste->property("prepared").toBool()) return;
            QJsonArray paths{QUrl::fromLocalFile(home+"/A/first").toString()};
            if (multi) paths.append(QUrl::fromLocalFile(home+"/A/second").toString());
            const QString sources = QString::fromUtf8(QJsonDocument(paths).toJson());
            check(QMetaObject::invokeMethod(paste,"accept",Q_ARG(QString,sources),Q_ARG(bool,true)));
        }
        break;
    case 3:
        if (!QFile::exists(dir+"/received")) return;
        enter(home+"/B");
        break;
    case 4: {
        if (path != home+"/B") return;
        QFile signal(dir+"/ready");
        check(signal.open(QIODevice::WriteOnly | QIODevice::NewOnly));
        break;
    }
    case 5:
        if (!QFile::exists(dir+"/consumed") || batch->property("busy").toBool()) return;
        if (undo && !QFile::exists(home+"/A/first")) return;
        if (path != home+(undo ? "/B" : "/C")) return;
        if (undo) {
            auto *message = visibleItem(w->contentItem(), "batchUndoMessage");
            if (!message) return;
            check(message->property("text").toString() == QStringLiteral("Изменения отменены."));
            if (redo) {
                auto *repeat = visibleItem(w->contentItem(), "batchRedoAction");
                if (!repeat) return;
                check(repeat->property("text").toString() == QStringLiteral("Повторить перемещение"));
                if (!click("batchRedoAction")) return;
                break;
            }
        }
        [[fallthrough]];
    case 6:
        if (redo) {
            if (batch->property("busy").toBool() || !batch->property("canUndo").toBool()) return;
            auto *label = visibleItem(w->contentItem(), "batchUndoMessage");
            if (!label) return;
            check(label->property("text").toString() == QStringLiteral("Объекты перемещены."));
            auto *reverse = visibleItem(w->contentItem(), "batchUndoAction");
            check(reverse && reverse->property("text").toString() == QStringLiteral("Отменить перемещение"));
        }
        frame("result");
        qApp->quit();
        return;
    }
    fprintf(stderr,"move notice stage %d\n",++step);
    return;
}
