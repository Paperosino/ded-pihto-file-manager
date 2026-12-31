#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <hics/motion/spring.h>
#include <memory>

int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    hics::motion::Spring spring({});
    if (spring.active())
        return 1;
    QQmlEngine engine;
    engine.addImportPath(MOTION_IMPORTS);
    QQmlComponent probe(&engine, QUrl::fromLocalFile(app.applicationDirPath() + "/Probe.qml"));
    std::unique_ptr<QObject> object(probe.create());
    if (!object) {
        qCritical().noquote() << probe.errorString();
        return 2;
    }
    return object->property("target").toDouble() == 0.75 &&
           object->property("active").toBool() ? 0 : 3;
}
