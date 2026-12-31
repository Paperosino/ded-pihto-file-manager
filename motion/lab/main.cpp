#include "manual.h"
#include "labclock.h"
#include "systemmotion.h"
#include "themecheck.h"
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QTimer>

int main(int argc, char** argv) {
    // Repeated synchronous grabs need a single render loop before first exposure.
    if (argc == 7 && QByteArrayView(argv[1]) == "--scenario" && (QByteArrayView(argv[5]) == "--frames" || QByteArrayView(argv[5]) == "--film"))
        qputenv("QSG_RENDER_LOOP", "basic");
    QGuiApplication app(argc, argv);
    qmlRegisterType<LabClock>("Hics.LabClock", 1, 0, "LabClock");
    QQmlApplicationEngine engine;
    engine.addImportPath(QCoreApplication::applicationDirPath() + "/" LAB_IMPORTS);
    if (app.arguments().value(1) == "--scenario") {
        const auto args = app.arguments();
        if ((args.size() != 5 && (args.size() != 7 || (args[5] != "--frames" && args[5] != "--film") || args[6].isEmpty())) || args[3] != "--output") return 2;
        return runManual(engine, args[2], args[4], args.value(6), args.value(5) == "--film");
    }
    engine.loadFromModule("Hics.MotionLab", app.arguments().contains("--nested") ? "Nested" : app.arguments().contains("--scenes") ? "Scenarios" : "Main");
    if (engine.rootObjects().isEmpty())
        return 1;
    if (!app.arguments().contains("--smoke") && !app.arguments().contains("--themes"))
        followSystemMotion(engine.rootObjects().first());
    if (app.arguments().contains("--themes"))
        return checkThemes(qobject_cast<QQuickWindow *>(engine.rootObjects().first()));
    if (app.arguments().contains("--smoke")) {
        QObject* root = engine.rootObjects().first();
        QObject* channel = root->findChild<QObject*>("channel");
        if (!channel)
            return 2;
        auto* poll = new QTimer(root);
        QObject::connect(poll, &QTimer::timeout, root, [root, channel, reversed = false]() mutable {
            const double x = channel->property("value").toDouble();
            if (!reversed && x > 0.1 && x < 0.9) {
                reversed = true;
                root->setProperty("expanded", false);
            } else if (reversed && !channel->property("active").toBool()) {
                QCoreApplication::exit(x == 0 && channel->property("velocity").toDouble() == 0 ? 0 : 3);
            }
        });
        poll->start(10);
        root->setProperty("expanded", true);
    }
    return app.exec();
}
