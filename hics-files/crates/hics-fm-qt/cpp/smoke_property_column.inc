// Exercise the actual View menu and look up a visible delegate by its URI.
if (qEnvironmentVariableIsSet("HICS_FM_TEST_PROPERTY")) {
    const auto id = qEnvironmentVariable("HICS_FM_TEST_PROPERTY");
    const auto expected = qEnvironmentVariable("HICS_FM_TEST_VALUE");
    const auto option = id.startsWith("field:") ? QStringLiteral("field:") :
                        id.startsWith("user.") ? QStringLiteral("user.") : id;
    auto* chooser = root->findChild<QObject*>("propertyChooser");
    auto* viewport = view->findChild<QQuickItem*>("listViewport");
    if (!viewport || (stage >= 103 && stage <= 105 && !chooser)) { fail("missing chooser or viewport"); return; }
    static QElapsedTimer step;
    auto advance = [&](int next) { stage = next; step.restart(); };
    // Arm after the popup has opened. A busy renderer may not have laid out the
    // Flow yet even when the GUI clock has already advanced past a transition.
    auto painted = [&] {
        if (barrierStage != stage) {
            barrierStage = stage;
            barrierSerial = frameSerial;
        }
        if (frameSerial > barrierSerial + 1) return true;
        window->update();
        return false;
    };
    if (step.isValid() && step.elapsed() > 3500) {
        window->grabWindow().save(m_output+".failure.png");
        std::fprintf(stderr, "expected=%s actual=%s\n", qPrintable(id), qPrintable(view->property("propertyId").toString()));
        fail("property stage stalled"); return;
    }
    if (stage == 0) {
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_REOPEN")) { advance(105); return; }
        if (!click("viewButton")) { fail("view button"); return; }
        advance(101); return;
    }
    if (stage == 101) {
        if (!menu->property("opened").toBool() || !painted()) return;
        if (!click("viewOptionsAction")) { fail("options entry"); return; }
        advance(110); return;
    }
    if (stage == 110) {
        auto* options = root->findChild<QObject*>("viewOptionsMenu");
        if (!options || !options->property("opened").toBool() || !painted()) return;
        if (!click("propertyColumnAction")) { fail("menu action"); return; }
        advance(102); return;
    }
    if (stage == 102) {
        if (!chooser || !chooser->property("opened").toBool() || !painted()) return;
        auto* button = visual(window->contentItem(), qPrintable("propertyOption-"+option));
        if (!button) { fail("property option"); return; }
        const auto point = button->mapToScene(QPointF(button->width()/2, button->height()/2));
        send(QEvent::MouseMove, point, Qt::NoButton);
        send(QEvent::MouseButtonPress, point, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, point, Qt::NoButton);
        advance(103); return;
    }
    if (stage == 103) {
        if (!painted()) return;
        if (chooser->property("selected").toString() != option) { fail("incorrect option"); return; }
        if (option != id) {
            if (!click("propertyKey")) { fail("missing key input"); return; }
            QKeyEvent key(QEvent::KeyPress, Qt::Key_unknown, Qt::NoModifier, id.mid(option.size()));
            QCoreApplication::sendEvent(window, &key);
        }
        advance(104); return;
    }
    if (stage == 104) {
        if (!painted()) return;
        if (chooser->property("key").toString() != id || !window->grabWindow().save(m_output+".options.png")) {
            fail("wrong key or missing capture"); return;
        }
        if (!click("propertyApply")) { fail("cannot apply"); return; }
        advance(105); return;
    }
    if (stage == 105) {
        if (chooser->property("visible").toBool() || view->property("propertyId").toString()!=id || !painted()) return;
        auto* heading = visual(header, "headingproperty");
        if (id.isEmpty()) {
            if (heading || visual(viewport,"detailproperty")) { fail("column remained visible"); return; }
        } else {
            if (!heading || heading->property("text").toString().isEmpty()) return;
            bool matched = false;
            for (int i=0; i<3; ++i) {
                QQuickItem* delegate = nullptr;
                QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,delegate),Q_ARG(int,i));
                if (!delegate || QUrl(delegate->property("entryUri").toString()).fileName()!="sample.png") continue;
                auto* cell = visual(delegate,"detailproperty");
                if (!cell || cell->property("text").toString()!=expected) return;
                const auto rect = cell->mapRectToScene(QRectF(QPointF(), cell->size()));
                const auto title = heading->mapRectToScene(QRectF(QPointF(), heading->size()));
                if (qAbs(rect.x()-title.x())>1 || qAbs(rect.width()-title.width())>1 ||
                    !viewport->mapRectToScene(QRectF(QPointF(), viewport->size())).adjusted(-1,-1,1,1).contains(rect)) {
                    qWarning() << rect << title << viewport->mapRectToScene(QRectF(QPointF(), viewport->size()));
                    window->grabWindow().save(m_output+".failure.png");
                    fail("misaligned or clipped value"); return;
                }
                matched = true;
            }
            if (!matched) return;
        }
        if (!window->grabWindow().save(m_output)) { fail("capture"); return; }
        std::fprintf(stderr,"PASS visible property [%s]\n",qPrintable(id));
        stage = 20;
        return;
    }
    return;
}
