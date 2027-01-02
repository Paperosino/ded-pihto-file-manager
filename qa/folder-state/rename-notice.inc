// A real QML window and an isolated Notifications peer. Coordinate by observable
// state instead of guessing how long preview generation or DBus will take.
const auto mode = QFileInfo(dir).fileName();
if (mode.startsWith("rename-")) {
    if (step==0 && !m->property("totalCount").toInt()) return;
    auto *dialog = find("batchRenameDialog");
    auto *model = find("batchRenameModel");
    auto *foreign = find("patternDialog");
    check(model && foreign && (step < 3 || dialog));
    const bool away = mode.contains("away");
    const bool blocked = mode.contains("blocked");
    const bool retired = mode.contains("retired-") || mode.endsWith("expired") || mode.endsWith("closed");
    const bool undo = !mode.contains("retired-") && mode.endsWith("undo") && !blocked;
    auto ready = [&] {
        QFile signal(dir+"/ready");
        check(signal.open(QIODevice::WriteOnly | QIODevice::NewOnly));
    };
    auto enter = [&](const QString &folder) {
        check(QMetaObject::invokeMethod(m,"openDirectory",Q_ARG(QString,folder)));
    };
    static QElapsedTimer quiet;
    switch (step) {
    case 0:
        if (!w->property("fontsReady").toBool()) return;
        enter(home+"/A");
        break;
    case 1:
        if (path != home+"/A" || m->property("totalCount").toInt()!=2) return;
        v->forceActiveFocus();
        QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
        break;
    case 2:
        if (v->property("selectionCount").toInt()!=2) return;
        QTest::keyClick(w,Qt::Key_F2);
        break;
    case 3:
        if (!dialog->property("opened").toBool() || model->property("busy").toBool()) return;
        if (!click("batchRenameApply")) return;
        break;
    case 4:
        if (!QFile::exists(dir+"/received") || model->property("busy").toBool()) return;
        check(dialog->property("opened").toBool() && model->property("canUndo").toBool());
        frame("applied");
        if (away) QTest::keyClick(w,Qt::Key_Escape);
        if (blocked) check(QMetaObject::invokeMethod(foreign,"open"));
        break;
    case 5:
        if (away && dialog->property("visible").toBool()) return;
        if (blocked && !foreign->property("opened").toBool()) return;
        if (away) enter(home+"/B");
        break;
    case 6:
        if (away && path!=home+"/B") return;
        ready();
        break;
    case 7:
        if (!QFile::exists(dir+"/sent")) return;
        quiet.start();
        break;
    case 8:
        if (!retired && !QFile::exists(dir+"/consumed")) return;
        if (model->property("busy").toBool() || quiet.elapsed()<500) return;
        if (undo && !QFile::exists(home+"/A/first")) return;
        check(dialog->property("visible").toBool()==(blocked || retired));
        check(foreign->property("visible").toBool()==blocked);
        check(path==home+(away && undo ? "/B" : "/A"));
        if (undo) {
            auto *message = visibleItem(w->contentItem(), "batchUndoMessage");
            if (!message) return;
            check(message->property("text").toString() == QStringLiteral("Изменения отменены."));
        }
        frame("result");
        qApp->quit();
        return;
    }
    fprintf(stderr,"rename notice stage %d\n",++step);
    return;
}
