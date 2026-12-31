#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QTimer>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlApplicationEngine engine;
    engine.addImportPath(IMPORTS);
    engine.load(QUrl::fromLocalFile(app.applicationDirPath() + "/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;
    if (!app.arguments().contains("--smoke"))
        return app.exec();
    auto *root = engine.rootObjects().first();
    auto *channel = root->findChild<QObject *>("channel");
    if (!channel || root->property("applied").toBool() ||
        !QMetaObject::invokeMethod(root, "toggle") || !root->property("applied").toBool())
        return 2;
    const bool panel = root->property("title").toString() == "HICS panel";
    if (channel->property("target").toDouble() != (panel ? 0 : 1))
        return 3;
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, root, [&, reversed = false]() mutable {
        double x = channel->property("value").toDouble();
        if (!reversed && x > 0.1 && x < 0.9) {
            reversed = true;
            if (!QMetaObject::invokeMethod(root, "toggle") || root->property("applied").toBool()
                || channel->property("target").toDouble() != 0 || !channel->property("active").toBool())
                app.exit(4);
        } else if (reversed && !channel->property("active").toBool()) {
            app.exit(x == 0 && !root->property("applied").toBool() ? 0 : 5);
        }
    });
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] { app.exit(6); });
    return app.exec();
}
