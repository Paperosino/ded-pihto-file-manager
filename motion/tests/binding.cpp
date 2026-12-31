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
            visible: true; width: 720; height: 240; color: "black"
            property string history: ""
            property var pending
            property bool accepted: false
            property bool open: false
            readonly property string key: menu.targetKey
            readonly property bool moving: menu.running
            function invalid(): void { accepted = menu.attach("D",Qt.rect(0,0,0,0)) }
            function hold(): void { pending = menu.beginCommand() }
            function deliver(): void { accepted = menu.invoke(pending, "remove") }
            function immediate(): void { accepted = menu.invoke(menu.beginCommand(), "remove") }
            FrameClock { id: clock; anchors.fill: parent }
            Repeater {
                model: ["A","B","C"]
                Rectangle {
                    required property int index
                    required property string modelData
                    id: row
                    x: 80 + 240*index; y: 20; width: 80; height: 40
                    color: "#222222"
                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.RightButton
                        onClicked: {
                            menu.attach(row.modelData,Qt.rect(row.x,row.y,row.width,row.height))
                            win.open=true
                        }
                    }
                }
            }
            MotionBlob {
                id: menu
                anchors.fill: parent
                anchor: Qt.rect(0,0,0,0)
                host: clock; expanded: win.open
                surfaceColor: "#eeaa55"
                onDismissRequested: win.open = false
                onCommandRequested: (key,command) => {
                    if (command==="remove") win.history += key
                }
                contentItem: Item {
                    implicitWidth: 160; implicitHeight: 88
                    Button {
                        x: 10; y: 12; width: 140; height: 60
                        text: "Remove " + menu.targetKey
                        property var ticket
                        onPressed: ticket = menu.beginCommand()
                        onClicked: menu.invoke(ticket,"remove")
                    }
                }
            }
        }
    )",QUrl("qrc:/binding.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host=win->findChild<FrameClock *>();
    if (!host) return 2;
    auto advance=[&](int ms) {
        host->at+=std::chrono::milliseconds(ms);
        QMetaObject::invokeMethod(win,"afterAnimating");
        return win->grabWindow();
    };
    auto open=[&](char key) {
        QTest::mouseClick(win,Qt::RightButton,Qt::NoModifier,QPoint(120+240*(key-'A'),40));
        return win->property("key").toString()==QString(QChar(key));
    };
    auto call=[&](const char *name) { return QMetaObject::invokeMethod(win,name); };
    auto history=[&] { return win->property("history").toString(); };
    if (!open('A')) return 3;
    advance(1000);
    if (!call("hold") || !open('C') || !call("immediate") || history()!="C") return 4;
    for (int step=0;step<18;++step) {
        const auto frame=advance(10);
        if (frame.isNull()) return 5;
        if (step==5 && argc>2) frame.save(QString::fromLocal8Bit(argv[2]));
        for (int y=60;y<200;++y)
            for (int x=220;x<500;++x)
                if (frame.pixelColor(x,y)!=QColor(Qt::black)) return 6;
        if (step==5 && (frame.pixelColor(120,63).red()<120 || frame.pixelColor(600,63).red()<120))
            return 7;
    }
    if (!open('A') || !call("deliver") || win->property("accepted").toBool() || history()!="C")
        return 8;
    QString expected="C";
    for (char key : std::string("BCABCABC")) {
        advance(15);
        if (!call("hold") || !open(key) || !call("deliver") || win->property("accepted").toBool()
            || !call("immediate") || history()!=(expected+=QChar(key))) return 9;
    }
    const auto final=advance(1000);
    if (win->property("moving").toBool() || host->activeCount()
        || final.pixelColor(120,63)!=QColor(Qt::black) || final.pixelColor(360,63)!=QColor(Qt::black))
        return 10;
    QTest::mouseClick(win,Qt::LeftButton,Qt::NoModifier,QPoint(600,114));
    if (history()!=expected+"C") return 11;
    if (!call("hold")) return 12;
    win->setProperty("open",false);
    if (!call("deliver") || win->property("accepted").toBool()) return 13;
    if (!open('A') || !call("hold") || !call("invalid") || win->property("accepted").toBool()
        || win->property("open").toBool() || !call("deliver") || win->property("accepted").toBool()
        || !call("immediate") || win->property("accepted").toBool() || history()!=expected+"C")
        return 14;
    advance(1000);
    return warned || host->activeCount() ? 15 : 0;
}
#include "binding.moc"
