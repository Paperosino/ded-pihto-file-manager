#pragma once
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>
#include <QTemporaryDir>

inline QQuickItem *sceneControl(QQuickItem *parent, const QString &name) {
    if (parent->isVisible() && parent->objectName() == name)
        return parent;
    for (auto *child : parent->childItems())
        if (auto match = sceneControl(child, name))
            return match;
    return nullptr;
}

inline int testScenes(QQuickWindow *window) {
    int scene = 0;
#define EXPECT(expr) do { if (!(expr)) { qCritical() << scene << __LINE__ << #expr; return 1; } } while (false)
    QTemporaryDir directory;
    EXPECT(directory.isValid());
    qputenv("HOME", directory.path().toUtf8());
    qputenv("XDG_CONFIG_HOME", directory.path().toUtf8());
    QStandardPaths::setTestModeEnabled(true);
    EXPECT(window && QTest::qWaitForWindowExposed(window));
    auto click = [&](const QString &name) {
        auto item = sceneControl(window->contentItem(), name);
        if (!item || !item->isVisible()) return false;
        QTest::mouseClick(window, Qt::LeftButton, {}, item->mapToScene(item->boundingRect().center()).toPoint());
        return true;
    };
    auto picker = window->findChild<QQuickItem *>("picker");
    EXPECT(picker);
    for (scene = 1; scene <= 12; ++scene) {
        picker->setProperty("currentIndex", scene - 1);
        EXPECT(click("play"));
        EXPECT(window->property("playing").toBool());
        EXPECT(QTest::qWaitFor([&] { return !window->property("playing").toBool(); }, 4000));
        EXPECT(click("export"));
        QFile file(window->property("saved").toString());
        EXPECT(file.fileName().startsWith(directory.path() + "/") && file.open(QIODevice::ReadOnly));
        const auto json = QJsonDocument::fromJson(file.readAll()).object();
        EXPECT(json["scene"].toInt() == scene);
        const auto events = json["events"].toArray();
        EXPECT(events.size() >= 4);
        const auto last = events.last().toObject()["state"].toObject();
        auto state = [&](QString action) {
            for (auto event : events)
                if (event.toObject()["action"].toString() == action)
                    return event.toObject()["state"].toObject();
            return QJsonObject{};
        };
        qInfo() << scene << last;
        if (qEnvironmentVariableIsSet("MOTION_CAPTURE_DIR")) {
            auto prefix = qEnvironmentVariable("MOTION_CAPTURE_DIR") + "/" + QString::number(scene);
            EXPECT(file.copy(prefix + ".json"));
            EXPECT(window->grabWindow().save(prefix + ".png"));
        }
        EXPECT(last["active"].toInt(-1) == 0 && !state("end").isEmpty());
        switch (scene) {
        case 1:
            EXPECT(last["target"].toBool() && last["depth"].toInt() == 1);
            EXPECT(state("Close")["v"].toDouble() > 0);
            EXPECT(last["x"] == last["resetX"] && last["v"].toDouble() == 0 && last["resetV"].toDouble() == 0);
            for (int time : {90,145}) {
                QJsonObject before, after;
                QJsonArray initial, changed;
                for (auto event : events) {
                    const auto e = event.toObject();
                    if (e["ms"].toInt() != time) continue;
                    const auto action = e["action"].toString();
                    auto v = e["state"].toObject()["velocity"].toArray();
                    if (action.startsWith("before ")) {
                        initial = v;
                        before = e["state"].toObject();
                    }
                    if (action == "Open" || action == "Close") {
                        changed = v;
                        after = e["state"].toObject();
                    }
                }
                qInfo() << time << before["v"] << after["v"] << before["resetV"] << after["resetV"];
                EXPECT(before["x"] == after["x"] && before["resetX"] == after["resetX"]);
                EXPECT(qAbs(before["resetV"].toDouble()) > 1 && after["resetV"].toDouble(-1) == 0);
                if (time == 90) {
                    EXPECT(before["v"] == before["resetV"] && before["x"] == before["resetX"]);
                } else {
                    EXPECT(qAbs(before["x"].toDouble() - before["resetX"].toDouble()) > 1);
                }
                EXPECT(initial.size() == 4 && initial == changed && qAbs(initial.at(2).toDouble()) > 1);
            }
            break;
        case 2:
            EXPECT(last["result"] == "C" && state("Reply A")["result"] == "C");
            break;
        case 3:
            EXPECT(last["calls"].toInt() == 1 && last["result"] == "C");
            break;
        case 4:
            EXPECT(state("List + sort")["list"].toBool() && !last["list"].toBool());
            EXPECT(last["selected"] == "B" && state("List + sort")["selected"] == "B");
            EXPECT(last["key"] == "B" && last["order"].toArray().last() == "B");
            break;
        case 5:
            EXPECT(qAbs(state("before Remove A")["fraction"].toDouble() - .5) < .02);
            EXPECT(last["removed"].toBool() && last["target"].toBool() && state("Remove A")["local"].toBool());
            break;
        case 6:
            EXPECT(state("Close")["local"].toBool() && !last["target"].toBool());
            EXPECT(last["scroll"].toInt() > 0 && last["scroll"] == state("Scroll")["scroll"]);
            break;
        case 7:
            EXPECT(state("Wide")["panel"] == state("before Wide")["panel"]);
            EXPECT(state("Wide")["panelX"] == state("before Wide")["panelX"]);
            EXPECT(state("Wide")["panelSpeed"] == state("before Wide")["panelSpeed"]);
            EXPECT(state("Wide")["panelSpeed"].toDouble() > 0);
            EXPECT(state("Narrow")["width"].toInt() == 620 && last["width"].toInt() == 900);
            EXPECT(qAbs(last["panel"].toDouble() - 864 * .45) < .1);
            break;
        case 8:
            EXPECT(state("Request")["depth"].toInt() == 2 && state("Esc")["depth"].toInt() == 1);
            EXPECT(last["depth"].toInt() == 0);
            break;
        case 9:
            EXPECT(last["cancelled"].toBool());
            EXPECT(state("Load")["pending"].toBool() && !last["pending"].toBool() && last["result"] == "");
            break;
        case 10:
            EXPECT(state("Grab")["driven"].toBool() && state("Move")["position"].toDouble() > .5);
            EXPECT(!last["driven"].toBool() && last["calls"].toInt() == 0 && last["position"].toDouble() == 0);
            break;
        case 11:
            EXPECT(state("Pause")["operation"] == "Pause" && state("Hide")["hidden"].toBool());
            EXPECT(last["visibleError"].toBool());
            break;
        case 12:
            EXPECT(last["off"].toBool() && last["calls"].toInt() == 30);
            break;
        }
        // A second pass uses real input events instead of the replay dispatcher.
        EXPECT(click("reset"));
        EXPECT(!window->property("playing").toBool());
        if (scene == 10) {
            auto area = sceneControl(window->contentItem(), "handle");
            EXPECT(area);
            auto first = area->mapToScene(QPointF(12, 20)).toPoint();
            QTest::mousePress(window, Qt::LeftButton, {}, first);
            QTest::mouseMove(window, first + QPoint(305, 0));
            EXPECT(area->property("driven").toBool() && area->property("position").toDouble() > .25);
            QTest::keyClick(window, Qt::Key_Escape);
            EXPECT(!area->property("driven").toBool());
            QTest::mouseRelease(window, Qt::LeftButton, {}, first + QPoint(305, 0));
        } else {
            for (const auto event : events) {
                auto action = event.toObject()["action"].toString();
                if (action == "frame" || action == "start" || action == "end" || action == "export"
                    || action.startsWith("before ")) continue;
                if (action == "Esc") QTest::keyClick(window, Qt::Key_Escape);
                else if (action == "Enter") QTest::keyClick(window, Qt::Key_Return);
                else EXPECT(click("act-" + action));
            }
        }
        auto view = window->property("view").value<QObject *>();
        EXPECT(view);
        EXPECT(QTest::qWaitFor([&] {
            auto clock = view->property("clock").value<QObject *>();
            return clock && clock->property("activeCount").toInt() == 0;
        }, 2500));
        EXPECT(click("export"));
        QFile second(window->property("saved").toString());
        EXPECT(second.fileName() != file.fileName() && second.open(QIODevice::ReadOnly));
        const auto manual = QJsonDocument::fromJson(second.readAll()).object()["events"].toArray();
        EXPECT(!manual.isEmpty());
        auto finalState = manual.last().toObject()["state"].toObject();
        for (auto field : {"key","target","pending","result","depth","calls","visibleError",
                           "removed","list","order","active","driven","off","cancelled","scroll","panel"}) {
            if (finalState[field] != last[field])
                qCritical() << field << finalState[field] << last[field];
            EXPECT(finalState[field] == last[field]);
        }
        if (scene == 11) {
            EXPECT(click("showCopy"));
            EXPECT(!view->property("hidden").toBool());
        }
    }
#undef EXPECT
    return 0;
}
