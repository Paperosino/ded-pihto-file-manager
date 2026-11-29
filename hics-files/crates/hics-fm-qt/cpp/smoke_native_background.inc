// Controlled Weston fixture: observe actual root; never synthesize Qt input here.
// Include inside SmokeProbe::check after root/model/window validation.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_BACKGROUND") == 1) {
    static bool initialized = false;
    static QElapsedTimer lifetime;
    const QString statePath = qEnvironmentVariable("HICS_FM_NATIVE_INPUT_STATE");
    if (!statePath.startsWith(QStringLiteral("/var/tmp/dpfm/"))) { QCoreApplication::exit(850); return; }
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* viewport = root->findChild<QQuickItem*>("listViewport");
    auto* projection = qobject_cast<QAbstractItemModel*>(model);
    if (!initialized) { lifetime.start(); initialized = true; }
    if (lifetime.elapsed() > 15000) { QCoreApplication::exit(851); return; }
    if (QFile::exists(statePath + QStringLiteral(".finish"))) {
        std::fprintf(stderr, "PASS: controlled native background input fixture completed; external driver owns assertions\n");
        QCoreApplication::exit(0); return;
    }
    if (view && viewport && projection && projection->rowCount() == 3 && !model->property("busy").toBool() && window->isExposed()) {
        static bool connected = false;
        if (!connected) {
            connected = true;
            view->setProperty("singleClickOpen", qEnvironmentVariableIntValue("HICS_FM_NATIVE_SINGLE_CLICK") == 1);
        }
        QQuickItem* rowItem = nullptr;
        if (QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, rowItem), Q_ARG(int, 0)) && rowItem) {
            const auto rowPoint = rowItem->mapToScene(QPointF(std::min(150.0, rowItem->width() / 2), rowItem->height() / 2));
            const auto background = viewport->mapToScene(QPointF(viewport->width() / 2, viewport->height() - 2));
            bool hitsRow = false;
            for (int index = 0; index < projection->rowCount(); ++index) {
                QQuickItem* candidate = nullptr;
                QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, candidate), Q_ARG(int, index));
                if (candidate && candidate->mapRectToScene(candidate->boundingRect()).contains(background)) hitsRow = true;
            }
            if (hitsRow) { QCoreApplication::exit(853); return; }
            const QJsonObject state{
                {"pid", static_cast<qint64>(QCoreApplication::applicationPid())},
                {"rowX", rowPoint.x()}, {"rowY", rowPoint.y()},
                {"backgroundX", background.x()}, {"backgroundY", background.y()},
                {"selectedCount", model->property("selectedCount").toInt()},
                {"pendingOpenRow", view->property("pendingOpenRow").toInt()},
                {"diagnosticAvailable", view->property("pendingOpenDiagnostic").isValid()},
                {"pendingDiagnostic", view->property("pendingOpenDiagnostic").toString()},
                {"singleClickOpen", view->property("singleClickOpen").toBool()},
                {"location", model->property("location").toString()},
                {"doubleClickInterval", QGuiApplication::styleHints()->mouseDoubleClickInterval()},
                {"elapsed", lifetime.elapsed()}
            };
            QSaveFile output(statePath);
            if (!output.open(QIODevice::WriteOnly) || output.write(QJsonDocument(state).toJson()) < 0 || !output.commit()) { QCoreApplication::exit(854); return; }
        }
    }
    QTimer::singleShot(10, this, &SmokeProbe::check);
    return;
}
