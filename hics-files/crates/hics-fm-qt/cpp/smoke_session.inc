if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_DEGRADED")) {
    static bool capturing = false;
    if (capturing) return;
    if (!window->isVisible() || model->property("busy").toBool()
            || model->property("count").toInt() < 1) {
        QTimer::singleShot(30, this, &SmokeProbe::check);
        return;
    }
    const auto expected = qEnvironmentVariable("HICS_FM_SMOKE_DEGRADED");
    if (model->property("location").toString() != expected || !model->property("error").toString().isEmpty()) {
        qWarning() << "bad startup directory" << model->property("location") << model->property("error");
        QCoreApplication::exit(416);
        return;
    }
    capturing = true;
    m_grab = window->contentItem()->grabToImage();
    if (!m_grab) { QCoreApplication::exit(417); return; }
    connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this] {
        QCoreApplication::exit(m_grab->saveToFile(m_output) ? 0 : 418);
    });
    return;
}
// Two independent processes, a shared private HOME and an actual view-state file.
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_SESSION")) {
    static int stage = 0;
    static QElapsedTimer elapsed;
    if (!elapsed.isValid()) elapsed.start();
    const bool restore = qEnvironmentVariable("HICS_FM_SMOKE_SESSION") == "restore";
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* right = root->findChild<QObject*>("folderModelSecondary");
    auto* other = root->findChild<QQuickItem*>("folderViewSecondary");
    if (elapsed.elapsed() > 8000) {
        qWarning() << "session timeout" << stage << root->property("splitOpen")
                   << (view ? view->property("mode") : QVariant())
                   << (right ? right->property("location") : QVariant())
                   << (other ? other->property("mode") : QVariant());
        QCoreApplication::exit(412); return;
    }
    QTimer::singleShot(35, this, &SmokeProbe::check);
    if (!view || model->property("busy").toBool() || model->property("count").toInt() != 3) return;
    const QString child = QDir::homePath() + "/folder";
    auto choose = [&](QQuickItem* pane, const char* mode, const char* action) {
        auto* item = root->findChild<QObject*>(action);
        pane->forceActiveFocus();
        return item && QMetaObject::invokeMethod(pane, "setMode", Q_ARG(QVariant, QString::fromLatin1(mode)))
            && QMetaObject::invokeMethod(item, "triggered");
    };
    if (!restore && stage == 0) {
        if (!choose(view, "tree", "defaultViewAction")) { QCoreApplication::exit(413); return; }
        root->setProperty("splitOpen", true);
        stage = 1; return;
    }
    if (!right || !other || right->property("busy").toBool() || !root->property("splitOpen").toBool()) return;
    if (!restore && stage == 1) {
        if (right->property("count").toInt() != 3) return;
        QMetaObject::invokeMethod(right, "openDirectory", Q_ARG(QString, child));
        stage = 2; return;
    }
    if (right->property("location").toString() != child || right->property("count").toInt()!=1) return;
    auto* tree = view->findChild<QQuickItem*>("treeViewport");
    if (!tree || view->property("mode").toString() != "tree") return;
    if (!restore && stage == 2) {
        root->setProperty("secondaryActive", true);
        if (!choose(other, "icons", "folderViewAction")) { QCoreApplication::exit(414); return; }
        root->setProperty("secondaryActive", false);
        view->forceActiveFocus();
        QQuickItem* row = nullptr;
        QMetaObject::invokeMethod(tree, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int,0));
        auto* button = row ? row->findChild<QQuickItem*>("treeTwisty-0") : nullptr;
        if (!button) return;
        const auto point = button->mapToScene(QPointF(button->width()/2,button->height()/2));
        QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
        QCoreApplication::sendEvent(window,&press);
        QCoreApplication::sendEvent(window,&release);
        stage=3; return;
    }
    if (tree->property("count").toInt()!=4 || other->property("mode").toString()!="icons"
        || view->property("outgoingViewTexture").toInt() >= 0 || other->property("outgoingViewTexture").toInt() >= 0) return;
    static QElapsedTimer settled;
    if (!settled.isValid()) settled.start();
    if (settled.elapsed() < 500) return;
    if (stage == 9) return;
    stage = 9;
    m_grab = window->contentItem()->grabToImage();
    connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this,root,restore] {
        if (!m_grab->saveToFile(m_output)) { QCoreApplication::exit(415);return; }
        if (restore) root->setProperty("splitOpen",false);
        qInfo() << "PASS pane session" << restore;
        if (!restore && qEnvironmentVariableIsSet("HICS_FM_SMOKE_WAIT_SIGNAL")) return;
        QCoreApplication::exit(0);
    });
    return;
}
