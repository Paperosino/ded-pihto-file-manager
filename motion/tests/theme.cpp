#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion
        QtObject {
            id: root
            property MotionTheme common: MotionTheme {
                appearance: ({accent: "blue", radius: 8})
                frequencies: ({compact: 36})
            }
            component Sample: Window {
                id: win
                width: 240; height: 100; visible: true
                property alias localTheme: local
                property alias itemTheme: item
                property alias channel: spring
                property alias driver: host
                MotionTheme { id: local; base: root.common }
                MotionTheme { id: item; base: local }
                MotionHost {
                    id: host
                    theme: local
                    Component.onCompleted: track(spring)
                    MotionScalar { id: spring; frequency: item.omega.compact }
                }
            }
            property Sample a: Sample {}
            property Sample b: Sample {}
            function verify(): int {
                if (!a.driver.attached || !b.driver.attached || a.channel.frequency !== 36
                    || b.channel.frequency !== 36 || a.itemTheme.omega.spatial !== 25)
                    return 2
                a.channel.target = 1
                b.channel.target = 1
                const id = a.channel.requestId
                a.localTheme.appearance = ({accent: "red"})
                a.localTheme.frequencies = ({compact: 40})
                if (a.channel.frequency !== 40 || b.channel.frequency !== 36
                    || a.channel.requestId !== id || !a.channel.active
                    || a.itemTheme.style.accent !== "red" || b.itemTheme.style.accent !== "blue")
                    return 3
                a.itemTheme.appearance = ({radius: 16})
                a.itemTheme.frequencies = ({compact: 48})
                common.frequencies = ({compact: 30})
                if (a.channel.frequency !== 48 || b.channel.frequency !== 30
                    || a.itemTheme.style.radius !== 16 || b.itemTheme.style.radius !== 8)
                    return 4
                a.itemTheme.frequencies = ({})
                if (a.channel.frequency !== 40)
                    return 5
                a.localTheme.restriction = MotionPolicy.Reduced
                if (a.channel.active || a.channel.value !== 1 || !b.channel.active
                    || a.driver.outcome(id) !== "Skipped" || b.driver.policy !== MotionPolicy.Full)
                    return 6
                common.restriction = MotionPolicy.Off
                a.driver.policy = MotionPolicy.Full
                a.channel.target = 0
                if (a.channel.active || a.channel.value !== 0 || b.channel.active
                    || a.driver.policy !== MotionPolicy.Off || b.driver.policy !== MotionPolicy.Off
                    || a.itemTheme.effectiveRestriction !== MotionPolicy.Off)
                    return 7
                common.restriction = MotionPolicy.Full
                if (a.driver.policy !== MotionPolicy.Reduced || b.driver.policy !== MotionPolicy.Full)
                    return 8
                common.base = a.itemTheme
                if (common.base !== null)
                    return 9
                return 0
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> root(example.create());
    if (!root) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    int result = -1;
    if (!QMetaObject::invokeMethod(root.get(), "verify", Q_RETURN_ARG(int, result)) || warned)
        return 10;
    qInfo() << "two-window inheritance check" << result;
    return result;
}
