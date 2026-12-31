#include "../lab/labclock.h"
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QTest>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<LabClock>("Hics.LabClock", 1, 0, "LabClock");
    const QStringList languages{"en_US","ru_RU","ar_EG"};
    for (int mode = 0; mode < 3; ++mode) {
        for (int i = 0; i < languages.size(); ++i) {
            const bool light = (mode+i)%2;
            QLocale::setDefault(QLocale(languages[i]));
            app.setLayoutDirection(QLocale().textDirection());
            bool warned = false;
            QQmlApplicationEngine engine;
            engine.addImportPath(argv[1]);
            QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
            engine.setInitialProperties({{"mode", mode}, {"light", light}});
            engine.load(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[2])));
            auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().value(0));
            qInfo() << languages[i] << mode << light;
            if (!window || !QTest::qWaitForWindowExposed(window)
                || window->property("language").toString() != languages[i].left(2)
                || window->property("rtl").toBool() != (i == 2)) return 1;
            auto check = [&](const char *method) {
                bool ok = false;
                if (QMetaObject::invokeMethod(window, method, Q_RETURN_ARG(bool, ok)) && ok && !warned)
                    return true;
                qCritical() << method << window->property("calls") << window->property("prior");
                return false;
            };
            if (!check("prepare")) return 2;
            auto capture = [&] {
                const auto image = window->grabWindow();
                const QColor accent(light ? "#125ba4" : "#ffafd3");
                return !image.isNull() && image.pixelColor(4,4) == QColor(light ? "#f6f7f9" : "#20191e")
                    && image.pixelColor(i == 2 ? 470 : 30, 380) == accent;
            };
            if (!capture()) return 3;
            QTest::mousePress(window, Qt::LeftButton, Qt::NoModifier, QPoint(232,380));
            QTest::mouseMove(window, QPoint(393,380));
            if (window->property("dragged").toDouble() < .8) return 7;
            QTest::mouseRelease(window, Qt::LeftButton, Qt::NoModifier, QPoint(393,380));
            if (window->property("proposals").toInt() != 1) return 8;
            QTest::mouseClick(window, Qt::LeftButton, Qt::NoModifier, QPoint(i == 2 ? 530 : 90, 380));
            if (!check("forward") || !capture()) return 4;
            QTest::keyClick(window, Qt::Key_Return);
            if (!check("reverse") || !capture()) return 5;
            QTest::keyClick(window, Qt::Key_Return);
            if (!check("finish") || !capture() || warned) return 6;
        }
    }
}
