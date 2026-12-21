// Use the same live window and real persisted preference writer for all transitions.
if (qEnvironmentVariableIsSet("HICS_FM_TEST_DISPLAY") && !m_viewStage) {
    static int step = 0;
    static int initialHeight = 0;
    static int initialGap = 0;
    auto* prefs = m_engine.rootContext()->contextProperty("hicsPreferences").value<QObject*>();
    auto* list = root->findChild<QObject*>("folderView");
    if (!prefs || !list) { finishSmoke(960); return; }
    if (step < 6) {
        QTimer::singleShot(30, this, &SmokeProbe::check);
        if (!prefs->property("ready").toBool() || prefs->property("busy").toBool()) return;
        auto evaluate = [&](const QString& code) {
            QQmlExpression expr(qmlContext(root), root, code);
            auto value = expr.evaluate();
            if (expr.hasError()) qWarning() << expr.error();
            return value;
        };
        auto height = list->property("rowHeight").toInt();
        auto gap = list->property("columnGap").toInt();
        const auto surface = evaluate("Theme.mSurface").value<QColor>();
        const auto expected = qEnvironmentVariable("HICS_FM_TEST_DISPLAY");
        if (!surface.isValid() || (step && (surface.lightness() > 127) != (step == 1 || (step == 5 && expected == "light")))) {
            qWarning() << "display surface" << step << surface; finishSmoke(961); return;
        }
        if (!step) {
            initialHeight = height;
            initialGap = gap;
        }
        if (step >= 3 && !(height > 0 && height < initialHeight && gap > 0 && gap < initialGap)) {
            qWarning() << "density" << initialHeight << height << initialGap << gap;
            finishSmoke(962); return;
        }
        if (step >= 4 && !evaluate("Theme.highContrast && Theme.focusRingColor === Theme.mOnSurface").toBool()) {
            finishSmoke(963); return;
        }
        if (step == 5) {
            for (int i=1; i<=12; ++i) {
                if (!evaluate(QString("Motion.reduced && Motion.duration('M%1') === 0").arg(i,2,10,QChar('0'))).toBool()) {
                    finishSmoke(964); return;
                }
            }
            qInfo() << "PASS live display" << expected << height << gap;
            ++step;
            return;
        }
        const QString command[] = {"hicsPreferences.requestThemeMode(1)", "hicsPreferences.requestThemeMode(2)",
            "hicsPreferences.requestCompactRows(true)", "hicsPreferences.requestHighContrast(true)",
            expected == "light" ? "hicsPreferences.requestThemeMode(1)" : "hicsPreferences.requestThemeMode(2)"};
        evaluate(command[step++]);
        return;
    }
}
