#include <QGuiApplication>
#include <QJsonDocument>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

static std::unique_ptr<QQuickWindow> scene(QQmlEngine &engine) {
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: root
            width: 440; height: 190; visible: true
            property bool destination: false
            property string wire
            property string key: "tab-7"
            readonly property int tabs: bar.count
            readonly property bool moving: effect.running
            readonly property int active: stage.activeCount
            readonly property string current: bar.currentItem?.identity ?? ""
            readonly property rect localBox: effect.localRect
            readonly property Item layer: stage.visualLayer
            MotionHost {
                id: stage
                anchors.fill: parent
                MotionTransfer { id: effect; host: stage; accent: "#ff00ff" }
                TabBar {
                    id: bar
                    x: root.destination ? 90 : 10
                    y: root.destination ? 72 : 10
                    width: root.destination ? 320 : 240
                    height: 44
                    TabButton { property string identity: "home"; text: "Home" }
                }
            }
            Component {
                id: tab
                TabButton { required property string identity; text: identity }
            }
            function insert(): void {
                const button = tab.createObject(bar, {identity: key})
                bar.addItem(button)
                bar.currentIndex = bar.count - 1
                button.forceActiveFocus()
            }
            function send(): bool {
                const button = bar.currentItem
                wire = JSON.stringify(effect.depart(button, button.identity, "tx-1"))
                bar.removeItem(button)
                return effect.activeKey === key && !effect.incoming
            }
            function receive(): bool {
                const button = bar.currentItem
                const ticket = JSON.parse(wire)
                return !effect.arrive(button, key, "stale", ticket)
                    && !effect.arrive(button, "other", "tx-1", ticket)
                    && effect.arrive(button, button.identity, "tx-1", ticket)
                    && !effect.arrive(button, button.identity, "tx-1", ticket)
                    && effect.activeKey === key && effect.incoming && button.activeFocus
            }
            function usable(): bool {
                return bar.currentItem.activeFocus && bar.currentItem.enabled
                    && stage.issuedCount() === stage.completedCount()
            }
        }
    )",QUrl("qrc:/transfer.qml"));
    auto *win = qobject_cast<QQuickWindow *>(example.create());
    if (!win) qWarning()<<example.errors();
    return std::unique_ptr<QQuickWindow>(win);
}

int main(int argc,char **argv) {
    QGuiApplication app(argc,argv);
    QQmlEngine first, second;
    bool warned = false;
    for (auto *engine : {&first,&second}) {
        engine->addImportPath(argv[1]);
        QObject::connect(engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    }
    auto src = scene(first);
    auto dst = scene(second);
    if (!src || !dst) return 1;
    dst->setProperty("destination",true);
    if (!QMetaObject::invokeMethod(src.get(),"insert")
        || !QTest::qWaitForWindowExposed(src.get()) || !QTest::qWaitForWindowExposed(dst.get())) return 2;
    auto call = [](QQuickWindow *win,const char *name) {
        bool ok = false;
        return QMetaObject::invokeMethod(win,name,Q_RETURN_ARG(bool,ok)) && ok;
    };
    auto layer = [](QQuickWindow *win) { return win->property("layer").value<QQuickItem *>(); };
    auto marker = [](QQuickWindow *win) {
        const auto frame = win->grabWindow();
        if (frame.isNull()) return -1;
        int n = 0;
        for (int y=0;y<frame.height();++y)
            for (int x=0;x<frame.width();++x) {
                const auto c = frame.pixelColor(x,y);
                if (c.red()>c.green()+40 && c.blue()>c.green()+40) ++n;
            }
        return n;
    };
    QPointer<QQuickItem> old = layer(src.get());
    if (!old || !layer(dst.get()) || old==layer(dst.get()) || src->property("tabs")!=2
        || src->property("current")!="tab-7" || !call(src.get(),"send")) return 3;
    const auto payload = src->property("wire").toString();
    const auto fields = QJsonDocument::fromJson(payload.toUtf8()).toVariant().toMap();
    if (fields.size()!=2 || fields["key"]!="tab-7" || fields["transaction"]!="tx-1"
        || src->property("tabs")!=1 || marker(src.get())<20) return 4;
    dst->setProperty("wire",payload);
    dst->requestActivate();
    if (!QTest::qWaitForWindowActive(dst.get()) || !QMetaObject::invokeMethod(dst.get(),"insert")) return 5;
    dst->grabWindow();
    if (!call(dst.get(),"receive") || dst->property("tabs")!=2 || marker(dst.get())<20) return 6;
    const auto a = src->property("localBox").toRectF(), b = dst->property("localBox").toRectF();
    qInfo()<<app.platformName()<<payload<<a<<b;
    if (a.y()!=10 || b.y()!=72 || a.width()==b.width() || !src->property("moving").toBool()
        || !dst->property("moving").toBool() || !src->close()) return 7;
    src.reset();
    if (old || !QTest::qWaitFor([&]{return !dst->property("moving").toBool();},2000)
        || dst->property("active")!=0 || dst->property("current")!="tab-7"
        || !call(dst.get(),"usable") || marker(dst.get())!=0) return 8;
    for (auto *item : layer(dst.get())->childItems())
        if (item->isVisible()) return 9;
    return warned;
}
