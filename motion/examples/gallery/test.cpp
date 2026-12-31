#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>

static QQuickItem *lookup(QQuickItem *parent, QString name) {
    if (parent->objectName() == name)
        return parent;
    for (auto child : parent->childItems())
        if (auto match = lookup(child, name))
            return match;
    return nullptr;
}

#define CHECK(expr) if (!(expr)) { qCritical() << __LINE__ << #expr; return 1; }
#define WAIT(expr) CHECK(QTest::qWaitFor([&] { return (expr); }, 3000))
int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QTemporaryDir tmp;
    CHECK(tmp.isValid())
    QVariantList photos;
    for (auto color : {Qt::red, Qt::blue}) {
        QImage photo(300, 200, QImage::Format_RGB32);
        photo.fill(color);
        auto path = tmp.filePath(QString::number(color) + ".png");
        CHECK(photo.save(path))
        photos.append(QVariantMap{{"picture", QUrl::fromLocalFile(path).toString()},
                                 {"caption", "Original"}, {"angle", 0}});
    }
    QQmlApplicationEngine engine;
    bool warning = false;
    QObject::connect(&engine, &QQmlEngine::warnings, [&] { warning = true; });
    engine.addImportPath(MOTION_IMPORTS);
    engine.setInitialProperties({{"photos", photos}});
    engine.load(QUrl::fromLocalFile(app.applicationDirPath() + "/Gallery.qml"));
    CHECK(!engine.rootObjects().isEmpty())
    auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    CHECK(window && QTest::qWaitForWindowExposed(window))
    auto item = [&](QString name) { return lookup(window->contentItem(), name); };
    auto click = [&](QString name) {
        auto button = item(name);
        if (!button || !button->isVisible() || !button->isEnabled())
            return false;
        QTest::mouseClick(window, Qt::LeftButton, {}, button->mapToScene(button->boundingRect().center()).toPoint());
        return true;
    };
    auto flight = item("flight");
    CHECK(flight)
    WAIT(item("photo0") && item("photo0")->isEnabled())
    CHECK(click("photo0"))
    WAIT(flight->property("presentation").toInt() == 1 && flight->property("windowRect").toRectF().width() > 200)
    QTest::keyClick(window, Qt::Key_Escape);
    CHECK(window->property("current").toInt() == -1 && !flight->property("running").toBool())
    CHECK(flight->property("sourceVisible").toBool() && window->property("url").toString().isEmpty())
    CHECK(click("photo1"))
    WAIT(flight->property("targetVisible").toBool() && item("preview")->property("status").toInt() == 1)
    auto center = item("preview")->mapToScene(item("preview")->boundingRect().center()).toPoint();
    CHECK(window->grabWindow().pixelColor(center) == QColor(Qt::blue))
    CHECK(click("tools"))
    WAIT(item("menu")->property("progress").toDouble() == 1)
    window->grabWindow().save("menu.png");
    WAIT(item("rotate") && item("rotate")->isVisible() && item("rotate")->isEnabled())
    CHECK(click("rotate"))
    WAIT(window->property("angle").toInt() == 90)
    item("caption")->setProperty("text", " ");
    CHECK(!item("apply")->isEnabled())
    item("caption")->setProperty("text", "Edited");
    CHECK(click("apply"))
    WAIT(window->property("current").toInt() == -1)
    CHECK(item("photo1")->property("caption") == "Edited" && item("photo1")->property("angle") == 90)
    CHECK(item("photo0")->property("caption") == "Original" && !warning)
    return 0;
}
