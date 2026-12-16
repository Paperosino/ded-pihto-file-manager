if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_RETURN_MODE")) {
    static int stage = 0, away = 0, anchorRow = -1, pointerRow = -1, initialZoom = 0;
    static qreal offset = 0;
    static QString lead;
    static QElapsedTimer elapsed;
    if (!elapsed.isValid()) elapsed.start();
    const auto mode = qEnvironmentVariable("HICS_FM_SMOKE_RETURN_MODE");
    auto* view = root->findChild<QQuickItem*>("folderView");
    const bool horizontal = mode == "gallery";
    const bool tree = mode == "tree";
    auto* pane = root->findChild<QQuickItem*>(horizontal ? "galleryRibbon" : tree ? "treeViewport"
                                                 : mode == "icons" ? "gridViewport" : "listViewport");
    const auto fail = [&](const char* reason) {
        qWarning() << "return history" << mode << stage << away << reason
                   << model->property("location") << model->property("selectionLeadUri")
                   << (pane ? pane->property("currentIndex") : QVariant())
                   << (pane ? pane->property(horizontal ? "contentX" : "contentY") : QVariant());
        QCoreApplication::exit(422);
    };
    if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../view-state-fixture")) {
        fail("uncontrolled fixture"); return;
    }
    if (elapsed.elapsed() > 7000) {
        if (view) {
            QQmlExpression history(qmlContext(view),view,
                "JSON.stringify([returnHistory.length,!!pendingReturn,mode,currentIndex])");
            qWarning() << "history" << history.evaluate().toString() << history.error();
        }
        fail("deadline"); return;
    }
    QTimer::singleShot(40, this, &SmokeProbe::check);
    if (!view || !window->isExposed() || model->property("busy").toBool() || model->property("refreshing").toBool()) return;
    if (stage == 0) {
        if (model->property("count").toInt() != 220) return;
        stage = 1;
        QMetaObject::invokeMethod(view, "setMode", Q_ARG(QVariant, mode));
        return;
    }
    if (stage == 3) {
        const auto next = away < 16 ? QDir::homePath() + "/via" + QString::number(away++) : QDir::homePath();
        if (next == QDir::homePath()) stage = 4;
        if (!QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, next))) fail("navigation");
        return;
    }
    if (!pane || pane->property("count").toInt() != 220 || !pane->isVisible()) return;
    auto eval = [&](const QString& code) {
        QQmlExpression expr(qmlContext(pane), pane, code);
        auto result = expr.evaluate();
        if (expr.hasError()) { qWarning() << expr.error(); fail("viewport expression"); }
        return result;
    };
    auto item = [&](int row) {
        QQuickItem* cell = nullptr;
        QMetaObject::invokeMethod(pane, "itemAtIndex", Q_RETURN_ARG(QQuickItem*,cell), Q_ARG(int,row));
        return cell;
    };
    if (stage == 1) {
        stage = 2;
        if (tree) eval("choose(8, 0, false)");
        else {
            view->setProperty("currentIndex",8);
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int,8), Q_ARG(int,0));
        }
        lead = model->property("selectionLeadUri").toString();
        if (lead.isEmpty()) { fail("missing selected identity"); return; }
        eval(horizontal ? "positionViewAtIndex(96,0);forceLayout();contentX+=7"
                        : "positionViewAtIndex(96,0);forceLayout();contentY+=7");
        return;
    }
    if (stage == 2) {
        anchorRow = eval("indexAt(contentX+12,contentY+12)").toInt();
        auto* anchor = item(anchorRow);
        if (!anchor || anchorRow < 60) { fail("fixture not scrolled"); return; }
        auto pos = anchor->mapToItem(pane, QPointF());
        offset = horizontal ? pos.x() : pos.y();
        stage = 3;
        return;
    }
    if (stage == 4) {
        auto* anchor = item(anchorRow);
        if (!anchor) return;
        auto pos = anchor->mapToItem(pane, QPointF());
        const auto actual = horizontal ? pos.x() : pos.y();
        if (qAbs(actual-offset) > 1 || model->property("selectionLeadUri").toString() != lead
            || pane->property("currentIndex").toInt() != 8 || model->property("selectedCount").toInt() != 1) {
            qWarning() << "anchor row, expected/actual, lead" << anchorRow << offset << actual << lead;
            fail("selection, cursor or scroll offset"); return;
        }
        qInfo() << "PASS 16-directory return" << mode << anchorRow << offset << lead;
        if (mode != "icons") { QCoreApplication::exit(0); return; }
        initialZoom = view->property("zoomLevel").toInt();
        const auto position = pane->mapToScene(QPointF(36,36));
        pointerRow = eval("indexAt(contentX+36,contentY+36)").toInt();
        stage = 5;
        QMouseEvent move(QEvent::MouseMove,position,position,Qt::NoButton,Qt::NoButton,Qt::ControlModifier);
        QCoreApplication::sendEvent(window,&move);
        QWheelEvent wheel(position,position,QPoint(),QPoint(0,360),Qt::NoButton,Qt::ControlModifier,Qt::ScrollUpdate,false);
        QCoreApplication::sendEvent(window,&wheel);
        return;
    }
    auto* pointed = item(pointerRow);
    if (!pointed || pointerRow < 60 || view->property("zoomLevel").toInt() <= initialZoom
        || !pane->boundingRect().intersects(pointed->mapRectToItem(pane, pointed->boundingRect()))
        || model->property("selectionLeadUri").toString() != lead || pane->property("currentIndex").toInt() != 8) {
        qWarning() << "row, zoom before/after, instantiated" << pointerRow << initialZoom << view->property("zoomLevel") << bool(pointed);
        fail("pointer anchor lost during grid zoom"); return;
    }
    qInfo() << "PASS grid pointer anchor" << pointerRow << "keyboard cursor 8";
    QCoreApplication::exit(0);
    return;
}
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_RESTORE_PATHS")) {
    static int stage = 0;
    static QElapsedTimer elapsed;
    if (!elapsed.isValid()) elapsed.start();
    const auto phase = qEnvironmentVariable("HICS_FM_SMOKE_RESTORE_PATHS");
    const auto leftPath = qEnvironmentVariable("HICS_FM_EXPECT_LEFT");
    const auto rightPath = qEnvironmentVariable("HICS_FM_EXPECT_RIGHT");
    auto* right = root->findChild<QObject*>("folderModelSecondary");
    auto* notice = root->findChild<QQuickItem*>("restoredFolderNotice");
    const auto fail = [&](const char* reason) {
        qWarning() << "restore paths" << phase << stage << reason << model->property("location")
                   << (right ? right->property("location") : QVariant())
                   << (notice ? notice->property("text") : QVariant());
        QCoreApplication::exit(420);
    };
    if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../view-state-fixture")) {
        fail("uncontrolled fixture"); return;
    }
    if (elapsed.elapsed() > 9000) { fail("deadline"); return; }
    if (stage == 3) return;
    QTimer::singleShot(30, this, &SmokeProbe::check);
    if (!window->isExposed() || model->property("busy").toBool()) return;
    if (phase == "save" && stage == 0) {
        stage = 1;
        root->setProperty("splitOpen", true);
        return;
    }
    if (!right || right->property("busy").toBool()) return;
    if (phase == "save" && stage == 1) {
        stage = 2;
        if (!QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, leftPath))
            || !QMetaObject::invokeMethod(right, "openDirectory", Q_ARG(QString, rightPath)))
            fail("navigation");
        return;
    }
    if (model->property("location").toString() != leftPath || right->property("location").toString() != rightPath) return;
    if (!model->property("error").toString().isEmpty() || !right->property("error").toString().isEmpty()) {
        fail("listing error"); return;
    }
    const bool fallback = phase == "missing";
    if (!notice || notice->isVisible() != fallback) { fail("notice visibility"); return; }
    if (fallback && (!notice->property("text").toString().contains("gone-left")
        || !notice->property("text").toString().contains("gone-right"))) {
        fail("notice lost original path"); return;
    }
    stage = 3;
    m_grab = window->contentItem()->grabToImage();
    if (!m_grab) { fail("capture"); return; }
    connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this] {
        qInfo() << "PASS restored pane locations";
        QCoreApplication::exit(m_grab->saveToFile(m_output) ? 0 : 421);
    });
    return;
}
if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_WINDOW_SIZE")) {
    static int stage = 0;
    const auto phase = qEnvironmentVariable("HICS_FM_SMOKE_WINDOW_SIZE");
    const auto fail = [&](const char* reason) {
        qWarning() << "window size" << phase << stage << reason << window->size()
                   << window->visibility() << window->screen()->availableSize();
        QCoreApplication::exit(419);
    };
    if (!QDir::homePath().startsWith("/var/tmp/dpfm/") || !QFile::exists(QDir::homePath() + "/../view-state-fixture")) {
        fail("uncontrolled fixture"); return;
    }
    if (!window->isExposed() || model->property("busy").toBool()) {
        QTimer::singleShot(30, this, &SmokeProbe::check); return;
    }
    const QSize normal(913, 587);
    const auto checkAgain = [&] {
        ++stage;
        QTimer::singleShot(0, this, &SmokeProbe::check);
    };
    if (phase == "resize" && stage == 0) {
        window->resize(normal);
        checkAgain(); return;
    }
    if (phase == "maximize" && stage == 0) {
        if (window->size() != normal) { fail("normal size before maximizing"); return; }
        window->showMaximized();
        checkAgain(); return;
    }
    if (phase == "fullscreen" && stage < 2) {
        if (!QMetaObject::invokeMethod(window, "toggleFullScreen")) { fail("fullscreen command"); return; }
        checkAgain(); return;
    }
    const bool maximized = phase == "maximize" || phase == "maximized";
    if (maximized) {
        if (window->visibility() != QWindow::Maximized) { fail("expected maximized"); return; }
    } else {
        const auto expected = phase == "clamp" ? window->screen()->availableSize()
            : phase == "invalid" ? QSize(1100, 760) : normal;
        if (window->size() != expected || window->visibility() != QWindow::Windowed) {
            fail("expected windowed dimensions"); return;
        }
    }
    qInfo() << "PASS client dimensions" << phase << window->size() << window->visibility();
    QCoreApplication::exit(0);
    return;
}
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
