// Consume the public component independently of both product wrappers.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PICKER") == 1) {
    static int stage = 0;
    static QPointer<QObject> popup;
    static QElapsedTimer deadline;
    static ulong timestamp = 7100000;
    if (!deadline.isValid()) deadline.start();
    auto fail = [&](const char* reason) {
        qWarning() << "picker" << stage << reason << window->activeFocusItem()
                   << (popup ? popup->property("resultJson") : QVariant());
        finishSmoke(91);
    };
    if (deadline.elapsed() > 16000) { fail("timeout"); return; }
    QTimer::singleShot(40, this, &SmokeProbe::check);
    const auto home = QDir::homePath();
    const auto uri = QUrl::fromLocalFile(home).toString(QUrl::FullyEncoded);
    if (!stage) {
        if (model->property("busy").toBool() || model->property("count").toInt() != 3) return;
        QQmlComponent consumer(&m_engine);
        consumer.setData(R"(import QtQuick
import Hics.Files 1.0
Item {
    FilePicker {
        objectName: "qaPicker"
        property string resultJson
        property int calls: 0
        onPicked: (uris, sources) => { resultJson = JSON.stringify(uris); calls++ }
    }
})", QUrl("qrc:/hics/files/PickerConsumer.qml"));
        auto* host = qobject_cast<QQuickItem*>(consumer.create());
        if (!host) { qWarning() << consumer.errors(); fail("consumer"); return; }
        host->setParent(root);
        host->setParentItem(window->contentItem());
        popup = host->findChild<QObject*>("qaPicker");
        if (!popup) { fail("missing picker"); return; }
        ++stage;
        return;
    }
    if (!popup || model->property("selectedCount").toInt() || model->property("location").toString() != home) {
        fail("main pane changed"); return;
    }
    auto openPicker = [&](int mode, const QString& category, const QString& start) {
        if (popup->property("visible").toBool()) return;
        popup->setProperty("mode", mode);
        popup->setProperty("category", category);
        popup->setProperty("startDirectory", start);
        QMetaObject::invokeMethod(popup, "open");
        ++stage;
    };
    auto expect = [&](int calls, const QJsonArray& expected) {
        if (popup->property("calls").toInt() != calls ||
            QJsonDocument::fromJson(popup->property("resultJson").toByteArray()).array() != expected) {
            fail("unexpected result"); return false;
        }
        return true;
    };
    if (stage == 1) { openPicker(1, "images", home); return; }
    if (stage == 4) { if (expect(1, {uri+"/file2.txt"})) openPicker(2, "documents", home); return; }
    if (stage == 9) { if (expect(2, {uri+"/file2.txt", uri+"/file10.txt"})) openPicker(0, "documents", home); return; }
    if (stage == 12) { if (expect(3, {uri+"/folder"})) openPicker(0, "documents", ""); return; }
    const auto archive = QString("archive://") + home + "/folder/sample.zip!/";
    if (stage == 15) {
        if (expect(3, {uri+"/folder"})) openPicker(2, "documents", archive);
        return;
    }
    if (stage == 21) {
        if (expect(4, {archive+"docs/a%20%21.txt", archive+"docs/b.txt"})) openPicker(1, "", home+"/folder");
        return;
    }
    const auto query = QString("search://") + QFileInfo(home).absolutePath() + "/picker.hicsquery";
    if (stage == 29) {
        if (expect(5, {uri+"/folder/sample.zip"})) openPicker(1, "images", query);
        return;
    }
    if (stage == 32 || stage == 34) {
        if (popup->property("visible").toBool()) return;
        popup->setProperty("localOnly", true);
        if (expect(6, {uri+"/folder/sample.zip"}))
            openPicker(0, "", stage == 32 ? archive : query);
        return;
    }
    if (stage == 36) {
        if (!popup->property("visible").toBool() && expect(6, {uri+"/folder/sample.zip"})) {
            qInfo("PICKER verified");
            finishSmoke(0);
        }
        return;
    }
    if (!popup->property("opened").toBool() || !popup->property("settled").toBool()) return;
    auto* directory = popup->findChild<QObject*>("pickerDestinationModel");
    if (!directory) { fail("missing model"); return; }
    std::function<QQuickItem*(QQuickItem*,QString)> find = [&](QQuickItem* parent, QString name) -> QQuickItem* {
        if (parent->objectName() == name && parent->isVisible()) return parent;
        for (auto* child : parent->childItems()) if (auto* match = find(child, name)) return match;
        return nullptr;
    };
    auto click = [&](QString name) {
        auto* item = find(window->contentItem(), name);
        if (!item || !item->isEnabled() || item->height() <= 0) return;
        const auto point = item->mapToScene(item->boundingRect().center());
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        move.setTimestamp(timestamp++); press.setTimestamp(timestamp++); release.setTimestamp(timestamp++);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        ++stage;
    };
    auto key = [&](int code) {
        QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier), release(QEvent::KeyRelease, code, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        ++stage;
    };
    const auto location = directory->property("location").toString();
    switch (stage) {
    case 2: case 5: click("pickerRow1"); break;
    case 3: click("pickerConfirm"); break;
    case 6: key(Qt::Key_Down); break;
    case 7: key(Qt::Key_Space); break;
    case 8:
        if (!window->grabWindow().save(m_output)) { fail("capture"); return; }
        click("pickerConfirm"); break;
    case 10: click("pickerRow0"); break;
    case 11: if (location == home+"/folder") click("pickerConfirm"); break;
    case 13: if (location == home+"/folder") click("pickerUpButton"); break;
    case 14: if (location == home) key(Qt::Key_Escape); break;
    case 16: if (location == archive) click("pickerRow0"); break;
    case 17: if (location == archive+"docs") click("pickerRow0"); break;
    case 18: key(Qt::Key_Down); break;
    case 19: key(Qt::Key_Space); break;
    case 20:
        if (!window->grabWindow().save(m_output+".archive.png")) {fail("archive capture");return;}
        click("pickerConfirm"); break;
    case 22:
        if (!find(window->contentItem(), "pickerArchive0")) return;
        if (!window->grabWindow().save(m_output+".entry.png")) {fail("entry frame");return;}
        click("pickerArchive0"); break;
    case 23: if (location == archive) click("pickerUpButton"); break;
    case 24: if (location == home+"/folder") click("pickerRow0"); break;
    case 25:
        if (directory->property("selectedCount").toInt() != 1) {fail("container selection");return;}
        key(Qt::Key_Right); break;
    case 26: if (location == archive) click("pickerUpButton"); break;
    case 27:
        if (location == home+"/folder" && directory->property("selectedCount").toInt()==0)
            click("pickerRow0");
        break;
    case 30:
        if (location == query && directory->property("count").toInt() == 1) click("pickerRow0");
        break;
    case 31:
        click("pickerConfirm");
        break;
    case 33: case 35: {
        auto* confirm = find(window->contentItem(), "pickerConfirm");
        if (!confirm || confirm->isEnabled() || !popup->property("pathEdited").toBool()) {
            fail("localOnly accepted a virtual address"); return;
        }
        key(Qt::Key_Escape);
        break;
    }
    case 28:
        click("pickerConfirm");
        break;
    }
    return;
}
