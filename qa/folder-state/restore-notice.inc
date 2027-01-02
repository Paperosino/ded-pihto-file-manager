if (QFileInfo(dir).fileName().startsWith("restore-")) {
    const auto test = QFileInfo(dir).fileName().mid(8);
    auto* trash = find("trashModel");
    auto* panel = find("trashPanel");
    auto* foreign = find("patternDialog");
    check(trash && panel && foreign);
    const bool conflict = test == "alternate" || test == "numbered" || test == "cancel";
    const bool silent = test == "cancel" || test == "failed";
    const bool ignored = test == "blocked" || test == "expired";
    static QElapsedTimer quiet;
    switch (step) {
    case 0:
        if (!m->property("totalCount").toInt() || !click("trashButton")) return;
        break;
    case 1: {
        if (!panel->property("opened").toBool() || trash->property("busy").toBool()) return;
        const auto entries = QJsonDocument::fromJson(trash->property("entries").toString().toUtf8()).array();
        if (entries.isEmpty()) return;
        // Never operate on a different volume's trash or an unexpected first row.
        check(entries.size() == 1 && entries.first().toObject()["original"].toString() == qEnvironmentVariable("ORIGINAL"));
        if (!click("trashRestore-0")) return;
        break;
    }
    case 2:
        if (conflict) {
            if (!find("trashRestoreConflict")->property("opened").toBool()) return;
            frame("conflict");
            if (test == "cancel") QTest::keyClick(w, Qt::Key_Escape);
            else if (!click("trashRestoreAlternative")) return;
        }
        break;
    case 3:
        if (trash->property("busy").toBool()) return;
        if (silent) {
            if (test == "failed" && trash->property("error").toString().isEmpty()) return;
            quiet.start();
        } else {
            if (!QFile::exists(dir+"/received")) return;
            if (test == "away") {
                if (!click("trashPanelClose")) return;
            } else if (test == "blocked") check(QMetaObject::invokeMethod(foreign, "open"));
        }
        break;
    case 4: {
        if (silent) {
            if (quiet.elapsed() < 600) return;
            check(!QFile::exists(dir+"/received") && trash->property("count").toInt()==1);
            if (test == "failed") {
                auto* error = visibleItem(w->contentItem(), "trashPanelError");
                check(error && error->x() > 0 && error->x()+error->width() < error->parentItem()->width());
            }
            frame("result");
            qApp->quit();
            return;
        }
        if (test == "blocked" && !foreign->property("opened").toBool()) return;
        if (test == "away" && panel->property("visible").toBool()) return;
        QFile ready(dir+"/ready");
        check(ready.open(QIODevice::NewOnly | QIODevice::WriteOnly));
        break;
    }
    case 5:
        if (!QFile::exists(dir+"/sent")) return;
        quiet.start();
        break;
    case 6:
        if (quiet.elapsed() < 500) return;
        if (ignored) {
            check(path == home && panel->property("opened").toBool());
            check(foreign->property("opened").toBool() == (test == "blocked"));
        } else {
            if (path != QFileInfo(qEnvironmentVariable("ORIGINAL")).absolutePath() ||
                panel->property("visible").toBool() || !m->property("count").toInt()) return;
        }
        frame("result");
        qApp->quit();
        return;
    }
    fprintf(stderr,"restore notice step %d\n",++step);
    return;
}
