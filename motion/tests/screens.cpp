#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QScreen>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    qputenv("QT_QPA_PLATFORM", QByteArray("offscreen:configfile=")+argv[2]);
    qputenv("QT_SCREEN_SCALE_FACTORS","1;1.25;1.5;2");
    qputenv("QT_SCALE_FACTOR","1");
    QGuiApplication app(argc,argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 320; color: "black"
            property real offset: 0
            readonly property real labelWidth: label.implicitWidth
            readonly property rect contact: blob.anchor
            Rectangle {
                id: button
                x: 128.25 + win.offset; y: 120.375 + win.offset
                width: 144; height: 40; color: "white"
                Text {
                    id: label
                    anchors.centerIn: parent
                    text: "Motion"; font.pixelSize: 24; color: "red"
                }
            }
            MotionBlob {
                id: blob
                anchors.fill: parent
                anchor: Qt.rect(button.x,button.y,button.width,button.height)
                surfaceColor: "white"; shadowRadius: 0
                expanded: true; preferredEdge: Qt.BottomEdge
                contentItem: Item { implicitWidth: 112; implicitHeight: 88 }
            }
        }
    )",QUrl("qrc:/screens.qml"));
    std::unique_ptr<QQuickWindow> win(qobject_cast<QQuickWindow *>(example.create()));
    const auto screens = app.screens();
    if (!win || screens.size()!=4 || !QTest::qWaitForWindowExposed(win.get())) {
        qWarning()<<example.errors()<<screens;
        return 1;
    }
    for (auto *s : screens) qInfo()<<s<<s->geometry()<<s->devicePixelRatio();
    const auto logical = win->property("labelWidth").toDouble();
    QSizeF original;
    const double scales[] = {1,1.25,1.5,2};
    for (int i : {0,1,2,3,2,1,0}) {
        auto *screen = screens.at(i);
        const auto scale = scales[i];
        win->setScreen(screen);
        win->setGeometry(QRect(screen->geometry().topLeft()+QPoint(20,20), QSize(400,320)));
        QCoreApplication::processEvents();
        qInfo()<<win->geometry()<<win->screen()<<win->effectiveDevicePixelRatio();
        if (!QTest::qWaitFor([&]{
            return win->screen()==screen && win->devicePixelRatio()==scale && win->isExposed();
        },1000)) {
            qWarning()<<screen<<win->screen()<<win->devicePixelRatio()<<scale;
            return 2;
        }
        for (double offset : {0.,.125,.375,.625,.875}) {
            win->setProperty("offset",offset);
            const auto frame = win->grabWindow();
            const auto box = win->property("contact").toRectF();
            if (box!=QRectF(128.25+offset,120.375+offset,144,40)
                || frame.size()!=QSize(400,320)*scale
                || qAbs(win->property("labelWidth").toDouble()-logical)>1) {
                qWarning()<<win->geometry()<<win->screen()<<frame.devicePixelRatio()<<box<<frame.size()<<scale<<logical<<win->property("labelWidth");
                return 3;
            }
            const auto mid = box.center().x()*scale;
            const auto edge = box.bottom()*scale;
            for (int y=int(edge-3*scale);y<=edge+12*scale;++y)
                for (int x=int(mid-50*scale);x<=mid+50*scale;++x)
                    if (frame.pixelColor(x,y)!=QColor(Qt::white)) {
                        qWarning()<<"gap"<<scale<<offset<<x<<y<<frame.pixelColor(x,y);
                        return 4;
                    }
            QRect ink;
            for (int y=int(box.top()*scale);y<edge;++y)
                for (int x=int(box.left()*scale);x<box.right()*scale;++x) {
                    const auto pixel = frame.pixelColor(x,y);
                    if (pixel.red()>pixel.green()+100)
                        ink |= QRect(x,y,1,1);
                }
            const auto size = QSizeF(ink.size())/scale;
            if (original.isEmpty()) original = size;
            if (!offset) qInfo()<<screen->name()<<scale<<size;
            if (size.isEmpty() || qAbs(size.width()-original.width())>2
                || qAbs(size.height()-original.height())>2) return 5;
        }
    }
    return warned;
}
