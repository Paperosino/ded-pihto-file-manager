#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QFileInfo>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QVariantList photos;
    for (const auto &path : app.arguments().mid(1)) {
        const QFileInfo file(path);
        photos.append(QVariantMap{{"picture", QUrl::fromLocalFile(file.absoluteFilePath()).toString()},
                                 {"caption", file.fileName()}, {"angle", 0}});
    }
    if (photos.isEmpty()) {
        qCritical("Usage: gallery IMAGE [IMAGE ...]");
        return 2;
    }
    QQmlApplicationEngine engine;
    engine.addImportPath(MOTION_IMPORTS);
    engine.setInitialProperties({{"photos", photos}});
    engine.load(QUrl::fromLocalFile(app.applicationDirPath() + "/Gallery.qml"));
    return engine.rootObjects().isEmpty() ? 1 : app.exec();
}
