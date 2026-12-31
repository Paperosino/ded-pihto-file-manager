#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class FrameClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    qmlRegisterType<FrameClock>("Test.Clock",1,0,"FrameClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 360
            property string device: "Speakers"
            property real level: 0.3
            property string chosen: ""
            property int requests: 0
            property int openings: 0
            readonly property rect box: panel.bodyRect
            readonly property bool moving: panel.running
            readonly property bool ready: panel.visible && panel.progress === 1
            readonly property string caption: heading.text
            readonly property real volume: slider.value
            FrameClock { id: clock; anchors.fill: parent }
            Button { id: outside; objectName: "outside"; x: 4; y: 4; text: "Other" }
            MotionBlob {
                id: panel; anchors.fill: parent
                host: clock; expanded: true
                anchor: Qt.rect(160,20,80,40)
                onVisibleChanged: win.openings++
                onActionFocusRequested: (key,control) => {
                    win.requests++
                    control.forceActiveFocus()
                }
                contentItem: Column {
                    Text {
                        id: heading
                        width: 240; height: 40
                        color: "white"; verticalAlignment: Text.AlignVCenter
                        text: win.device + " " + Math.round(100*win.level) + "%"
                    }
                    Slider { id: slider; width: 240; height: 40; value: win.level }
                    Repeater {
                        id: rows
                        model: ["A","B","C","D"]
                        Button {
                            required property string modelData
                            objectName: modelData
                            width: 240; height: 40
                            enabled: modelData !== "X"
                            text: "Play " + modelData
                            onClicked: win.chosen = modelData
                        }
                    }
                }
            }
            function snapshot() {
                const result = []
                for (let i=0; i<rows.count; ++i) {
                    const row = rows.itemAt(i)
                    result.push({key: row.modelData, control: row})
                }
                return result
            }
            function start(): void { rows.itemAt(1).forceActiveFocus() }
            function changeText(): void {
                panel.updateActions(snapshot, () => {
                    win.device = "Headphones"
                    win.level = 0.8
                })
            }
            function reorder(): void {
                panel.updateActions(snapshot, () => { rows.model = ["D","X","A","C","B"] })
            }
            function removeLast(): void {
                panel.updateActions(snapshot, () => { rows.model = ["D","X","A","C"] })
            }
            function insert(): void {
                panel.updateActions(snapshot, () => { rows.model = ["A","C","D","X"] })
            }
            function removeMiddle(): void {
                panel.updateActions(snapshot, () => { rows.model = ["A","D","X"] })
            }
            function skipDisabled(): void {
                panel.updateActions(snapshot, () => { rows.model = ["A","X"] })
            }
            function leave(): void {
                outside.forceActiveFocus()
                panel.updateActions(snapshot, () => { rows.model = ["D","C","B","A"] })
            }
        }
    )",QUrl("qrc:/update.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host=win->findChild<FrameClock *>();
    if (!host) return 2;
    const auto issued=host->issuedCount();
    const auto openings=win->property("openings");
    auto step=[&](const char *method,const char *target) {
        if (!QMetaObject::invokeMethod(win,method)) return false;
        QCoreApplication::processEvents();
        const auto frame=win->grabWindow();
        auto *focus=win->activeFocusItem();
        const auto box=win->property("box").toRectF();
        qInfo() << method << focus << box << win->property("requests");
        if (argc>2 && QByteArray(method)=="reorder") frame.save(QString::fromLocal8Bit(argv[2]));
        return !frame.isNull() && focus && focus->objectName()==target
            && (focus->objectName()=="outside" || box.contains(focus->mapRectToScene(focus->boundingRect())))
            && win->property("ready").toBool() && !win->property("moving").toBool()
            && host->issuedCount()==issued && win->property("openings")==openings;
    };
    if (!step("start","B")) return 3;
    QPointer<QQuickItem> original=win->activeFocusItem();
    if (!step("changeText","B") || !original || original!=win->activeFocusItem()
        || win->property("requests").toInt() || win->property("caption").toString()!="Headphones 80%"
        || win->property("volume").toDouble()!=0.8) return 4;
    const auto initial=win->property("box").toRectF();
    if (!step("reorder","B") || original==win->activeFocusItem()
        || win->property("box").toRectF().height()<=initial.height()) return 5;
    QTest::keyClick(win,Qt::Key_Space);
    if (win->property("chosen").toString()!="B") return 6;
    if (!step("removeLast","C") || !step("insert","C") || !step("removeMiddle","D")
        || !step("skipDisabled","A") || !step("leave","outside")) return 7;
    return warned ? 8 : 0;
}
#include "update.moc"
