// Real properties entry and pointer routes. The external driver checks xattrs and history.
if (qEnvironmentVariableIsSet("HICS_FM_TEST_ANNOTATION")) {
    static int stage = 0;
    static bool waiting = false;
    if (waiting) return;
    auto advance = [&](int next) {
        stage = next;
        waiting = true;
        QTimer::singleShot(100, this, [this] { waiting = false; check(); });
    };
    auto failEdit = [&](const char* reason) {
        qWarning() << "annotation probe" << stage << reason << metadata->property("annotationStatus");
        window->grabWindow().save(m_output + ".failure.png");
        finishSmoke(957);
    };
    std::function<QQuickItem*(QQuickItem*, const QString&)> findItem;
    findItem = [&](QQuickItem* parent, const QString& name) -> QQuickItem* {
        if (parent->objectName() == name && parent->isVisible()) return parent;
        for (auto* child : parent->childItems())
            if (auto* match = findItem(child, name)) return match;
        return nullptr;
    };
    auto click = [&](const QString& name) {
        auto* target = findItem(window->contentItem(), name);
        if (!target || !target->isEnabled()) return false;
        const auto point = target->mapToScene(QPointF(target->width()/2, target->height()/2));
        if (!window->contentItem()->boundingRect().contains(point)) return false;
        QMouseEvent down(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent up(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &down);
        QCoreApplication::sendEvent(window, &up);
        return true;
    };
    auto* editor = root->findChild<QObject*>("annotationEditor");
    if (!editor) { failEdit("missing editor"); return; }
    const auto test = qEnvironmentVariable("HICS_FM_TEST_ANNOTATION");
    const auto group = qEnvironmentVariable("HICS_FM_TEST_GROUP");
    const auto choice = qEnvironmentVariable("HICS_FM_TEST_CHOICE");
    if (stage == 0) { advance(1); return; }
    if (stage == 1) {
        advance(2);
        if (!click("editMetadata")) failEdit("properties action");
        return;
    }
    if (stage == 2) {
        if (!editor->property("opened").toBool()) { advance(2); return; }
        advance(3);
        if (!click("annotationGroup"+group)) failEdit("group");
        return;
    }
    if (stage == 3) {
        advance(4);
        if (!click("annotationAction"+choice)) failEdit("action");
        return;
    }
    if (stage == 4) {
        if (editor->property("action").toString() != test) { failEdit("wrong action"); return; }
        auto fill = [&](const QString& name, const char* key) {
            auto* input = findItem(window->contentItem(), name);
            if (!input || !click(name) || !input->hasActiveFocus()) return false;
            const auto value = qEnvironmentVariable(key);
            QKeyEvent select(QEvent::KeyPress, Qt::Key_A, Qt::ControlModifier);
            QCoreApplication::sendEvent(window, &select);
            QKeyEvent type(QEvent::KeyPress, Qt::Key_unknown, Qt::NoModifier, value);
            QCoreApplication::sendEvent(window, &type);
            return input->property("text").toString() == value;
        };
        if (!fill("annotationFirst", "HICS_FM_TEST_FIRST")
            || (editor->property("pair").toBool() && !fill("annotationSecond", "HICS_FM_TEST_SECOND"))) {
            failEdit("text input"); return;
        }
        advance(5); return;
    }
    auto revealed = [&](const QString& name) {
        auto* field = findItem(window->contentItem(), name);
        auto* area = findItem(window->contentItem(), "annotationScroll");
        return area && field && area->mapRectToScene(area->boundingRect()).adjusted(-1,-1,1,1)
            .contains(field->mapRectToScene(field->boundingRect()));
    };
    if (stage == 5) {
        if (!revealed("annotationFirst") || (editor->property("pair").toBool() && !revealed("annotationSecond"))) {
            failEdit("clipped input"); return;
        }
        if (!window->grabWindow().save(m_output)) { failEdit("capture"); return; }
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_CONFLICT")) {
            QFile ready(m_output + ".ready");
            if (!ready.open(QIODevice::NewOnly | QIODevice::WriteOnly)) { failEdit("handshake"); return; }
        }
        advance(6); return;
    }
    if (stage == 6) {
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_CONFLICT") && !QFile::exists(m_output+".changed")) {
            advance(6); return;
        }
        advance(7);
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_DISMISS")) {
            QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &escape);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &release);
        } else if (!click("annotationSave")) failEdit("apply");
        return;
    }
    const int status = metadata->property("annotationStatus").toInt();
    if (status == 1 || metadata->property("busy").toBool()) { advance(7); return; }
    const int expected = qEnvironmentVariableIntValue("HICS_FM_TEST_EXPECT_ERROR");
    if (expected == 8 && editor->property("issue").toString()
        != QStringLiteral("Сервер NFS ограничивает изменение метаданных файла.")) {
        failEdit("missing localized server refusal");
        return;
    }
    if (status != expected || editor->property("visible").toBool() != (expected != 0)
        || (expected && (editor->property("issue").toString().isEmpty() || !revealed("annotationIssue")))
        || !metadata->property("error").toString().isEmpty()
        || !window->grabWindow().save(m_output+".result.png")) {
        failEdit("unexpected result"); return;
    }
    std::fprintf(stderr, "PASS annotation UI %s\n", test.toUtf8().constData());
    finishSmoke(0);
    return;
}
