#pragma once
#include <QQuickWindow>
#include <QTest>

inline int testPlayback(QQuickWindow *window) {
#define VERIFY(expr) do { if (!(expr)) { qCritical() << __LINE__ << #expr; return 1; } } while (false)
    VERIFY(window && QTest::qWaitForWindowExposed(window));
    auto item = [&](const char *name) { return window->findChild<QQuickItem *>(name); };
    auto center = [&](const char *name) {
        auto target = item(name);
        return target->mapToScene(target->boundingRect().center()).toPoint();
    };
    auto click = [&](const char *name) {
        QTest::mouseClick(window, Qt::LeftButton, {}, center(name));
    };
    for (auto name : {"choice", "replay", "speed", "pause", "step", "reverse", "drag", "plot"}) {
        VERIFY(item(name) && item(name)->isVisible());
        VERIFY(window->contentItem()->boundingRect().contains(center(name)));
    }
    auto prop = [&](const char *name) { return window->property(name); };
    auto channel = window->findChild<QObject *>("channel");
    VERIFY(channel);
    auto x = [&] { return channel->property("value").toDouble(); };
    auto scripted = [&] { return prop("scripted").toBool(); };
    item("speed")->setProperty("value", 1);
    VERIFY(prop("rate").toDouble() == 0.1);
    click("replay");
    click("pause");
    VERIFY(scripted() && prop("paused").toBool());
    const int start = prop("elapsedUs").toInt();
    const double held = x();
    for (int i = 0; i < 4; ++i)
        VERIFY(!window->grabWindow().isNull());
    VERIFY(prop("elapsedUs").toInt() == start && x() == held);
    click("step");
    VERIFY(QTest::qWaitFor([&] { return x() > held; }));
    VERIFY(prop("elapsedUs").toInt() == start + 16667 && prop("paused").toBool());
    click("pause");
    VERIFY(!prop("paused").toBool());
    VERIFY(QTest::qWaitFor([&] { return x() > .15; }));
    QTest::mousePress(window, Qt::LeftButton, {}, center("reverse"));
    VERIFY(!scripted());
    QTest::mouseRelease(window, Qt::LeftButton, {}, center("reverse"));
    VERIFY(!prop("expanded").toBool());
    VERIFY(QTest::qWaitFor([&] { return prop("elapsedUs").toInt() > 150000; }));
    VERIFY(!prop("expanded").toBool());
    click("replay");
    QTest::mousePress(window, Qt::LeftButton, {}, center("drag"));
    VERIFY(!scripted() && item("drag")->property("driven").toBool());
    QTest::mouseRelease(window, Qt::LeftButton, {}, center("drag"));
    item("speed")->setProperty("value", 20);
    VERIFY(prop("rate").toDouble() == 2);
    for (int scene : {1, 2, 0}) {
        item("choice")->setProperty("currentIndex", scene);
        click("replay");
        VERIFY(scripted());
        VERIFY(QTest::qWaitFor([&] { return !scripted(); }, 2000));
        VERIFY(x() == (scene == 1 ? 0 : 1));
        VERIFY(prop("cursor").toInt() == (scene == 1 ? 2 : scene == 2 ? 5 : 3));
    }
    VERIFY(item("plot")->property("points").toInt() > 5);
    auto frame = window->grabWindow();
    if (qEnvironmentVariableIsSet("MOTION_CAPTURE_DIR"))
        VERIFY(frame.save(qEnvironmentVariable("MOTION_CAPTURE_DIR") + "/playback.png"));
    for (int mode : {1, 2}) {
        item("mode")->setProperty("currentIndex", mode);
        click("replay");
        VERIFY(QTest::qWaitFor([&] { return !scripted(); }));
        VERIFY(prop("effectiveMode").toInt() == mode && x() == 1);
    }
    click("scenes");
    VERIFY(QTest::qWaitFor([&] {
        for (auto *other : QGuiApplication::topLevelWindows())
            if (other != window && other->isVisible() && other->findChild<QObject *>("picker"))
                return true;
        return false;
    }));
#undef VERIFY
    return 0;
}
