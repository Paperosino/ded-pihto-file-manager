#ifdef HICS_LAB_GSETTINGS
#include <gio/gio.h>
#endif
#include "../lab/systemmotion.h"
#include "../lab/labclock.h"
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QTest>
#include "playback.h"
#include "scenes.h"
#include <memory>

int main(int argc, char **argv) {
    // Never change a desktop setting, even when invoked outside CTest.
    qputenv("GSETTINGS_BACKEND", "memory");
    QGuiApplication app(argc, argv);
    qmlRegisterType<LabClock>("Hics.LabClock", 1, 0, "LabClock");
    QQmlApplicationEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    engine.load(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[2])));
    auto *root = engine.rootObjects().value(0);
    if (!root) return 1;
    if (argc == 4 && QByteArray(argv[3]) == "--scenes")
        return testScenes(qobject_cast<QQuickWindow *>(root)) || warned;
    if (argc == 4 && QByteArray(argv[3]) == "--playback")
        return testPlayback(qobject_cast<QQuickWindow *>(root)) || warned;
    auto *mode = root->findChild<QObject *>("mode");
    auto *spring = root->findChild<QObject *>("channel");
    if (!mode || !spring) return 2;
    auto effective = [&] { return root->property("effectiveMode").toInt(); };
    auto active = [&] { return spring->property("active").toBool(); };
    auto value = [&] { return spring->property("value").toDouble(); };
    auto reverse = [&] {
        root->setProperty("expanded", true);
        if (!QTest::qWaitFor([&] { return active() && value() > .25 && value() < .95; })) return false;
        root->setProperty("expanded", false);
        return QTest::qWaitFor([&] {
            return active() && value() > 0 && spring->property("velocity").toDouble() < 0;
        });
    };
    auto stopped = [&] {
        return !root->property("expanded").toBool() && !active() && value() == 0
            && spring->property("velocity").toDouble() == 0;
    };
    if (!reverse()) return 3;
    mode->setProperty("currentIndex", 1);
    if (effective() != 1 || !stopped()) return 4;
    mode->setProperty("currentIndex", 0);
    if (effective() || !stopped()) return 5;
    qInfo() << "PASS manual reversal without provider";
#ifdef HICS_LAB_GSETTINGS
    auto *source = g_settings_schema_source_get_default();
    auto *schema = source ? g_settings_schema_source_lookup(source, "org.gnome.desktop.interface", true) : nullptr;
    if (schema && g_settings_schema_has_key(schema, "enable-animations")) {
        std::unique_ptr<GSettings, decltype(&g_object_unref)> settings(
            g_settings_new_full(schema, nullptr, nullptr), g_object_unref);
        g_settings_schema_unref(schema);
        auto allow = [&](bool yes) { return g_settings_set_boolean(settings.get(), "enable-animations", yes); };
        if (!allow(true)) return 6;
        followSystemMotion(root);
        if (!reverse() || !allow(false)) return 7;
        if (!QTest::qWaitFor([&] { return effective() == 1; }) || !stopped()
            || mode->property("currentIndex").toInt() != 0) return 8;
        root->setProperty("expanded", true);
        if (active() || value() != 1) return 9;
        mode->setProperty("currentIndex", 2);
        if (effective() != 2 || !allow(true) || effective() != 2) return 10;
        mode->setProperty("currentIndex", 0);
        if (!QTest::qWaitFor([&] { return effective() == 0; }) || active() || value() != 1) return 11;
        qInfo() << "PASS GSettings reversal, stricter local Off and restore";
    } else {
        if (schema) g_settings_schema_unref(schema);
        qInfo() << "No desktop schema; manual fallback only";
    }
#endif
    return warned ? 12 : 0;
}
