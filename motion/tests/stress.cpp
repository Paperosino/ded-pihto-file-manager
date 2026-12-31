#include "../lab/labclock.h"
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QQmlApplicationEngine>
#include <QTest>
#include <random>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<LabClock>("Hics.LabClock", 1, 0, "LabClock");
    if (argc != 3) return 1;
    for (unsigned seed : {7, 31, 42, 91, 257, 1024, 4099, 65537, 100003, 20261231}) {
        QString reference;
        for (int mode : {2, 0, 1}) {
            bool warned = false;
            QQmlApplicationEngine engine;
            engine.addImportPath(argv[1]);
            QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
            engine.setInitialProperties({{"mode", mode}});
            engine.load(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[2])));
            auto *win = qobject_cast<QQuickWindow *>(engine.rootObjects().value(0));
            if (!win || !QTest::qWaitForWindowExposed(win)) return 2;
            std::mt19937 rng(seed);
            int generation = 1, actions = 0, replies = 0, late = 0, themes = 0;
            bool pending = false, stale = false, opened = false, popup = false;
            QString last;
            for (int i = 0; i < 500; ++i) {
                int op = rng() % 8, dt = 1 + rng() % 33;
                QPointer<QQuickItem> prior = win->property("recipient").value<QQuickItem *>();
                bool ok = false;
                if (!prior || !QMetaObject::invokeMethod(win, "step", Q_RETURN_ARG(bool, ok),
                        Q_ARG(int, op), Q_ARG(int, dt)) || !ok || warned) {
                    qCritical() << seed << mode << i << op;
                    return 3;
                }
                switch (op) {
                case 0: opened = !opened; break;
                case 1: ++themes; break;
                case 2:
                    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
                    if (prior) return 4;
                    ++generation;
                    [[fallthrough]];
                case 3: pending = stale = true; break;
                case 4: late += stale; break;
                case 5: replies += pending; pending = false; break;
                case 6:
                    ++actions;
                    popup = true;
                    last = QString::number(generation) + "/choose";
                    break;
                case 7: popup = false; break;
                }
                if (win->color() != QColor(themes%2 ? "#f6f7f9" : "#20191e")) return 8;
                if (win->property("actions").toInt() != actions || win->property("last").toString() != last)
                    return 5;
            }
            QString result;
            if (!QMetaObject::invokeMethod(win, "finish", Q_RETURN_ARG(QString, result))
                || warned || !themes || !late || !actions || generation == 1) return 6;
            QJsonArray expected{generation, bool(themes%2), opened, actions, last, replies, late, pending, popup};
            if (mode == 2) reference = result;
            if (result != reference || QJsonDocument::fromJson(result.toUtf8()).array() != expected) {
                qCritical() << seed << mode << result << reference << expected;
                return 7;
            }
            qInfo() << seed << mode << result;
        }
    }
}
