#include "host.h"
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>
#include <QThreadPool>
#include <QTimer>
#include <memory>

class SlowHost : public MotionHost {
    Q_OBJECT
public:
    // Only the visual clock is scaled. Input and the copy worker run normally.
    QElapsedTimer elapsed;
    SlowHost() { elapsed.start(); }
    Time readTime() const override {
        return Time(std::chrono::duration_cast<Time::duration>(
            std::chrono::nanoseconds(elapsed.nsecsElapsed()/10)));
    }
};

class Fixture : public QObject {
    Q_OBJECT
public:
    QTemporaryDir root;
    QThreadPool pool;
    int submitted = 0;
    bool prepare() {
        QFile f(root.filePath("folder/source"));
        return root.isValid() && QDir(root.path()).mkdir("folder")
            && f.open(QIODevice::NewOnly|QIODevice::WriteOnly) && f.write("payload")==7 && f.flush();
    }
    Q_INVOKABLE void submit(const QString &directory) {
        if (directory != root.filePath("folder")) return;
        ++submitted;
        pool.start([src=QDir(directory).filePath("source"),dst=root.filePath("copy")] {
            QFile::copy(src,dst);
        });
    }
};

int main(int argc,char **argv) {
    QGuiApplication app(argc,argv);
    if (argc<3) return 1;
    qmlRegisterType<SlowHost>("Test.Input",1,0,"SlowHost");
    Fixture fixture;
    if (!fixture.prepare()) return 2;
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Input
        import Hics.Motion 1.0
        import "."
        Window {
            id: win
            required property var worker
            required property string root
            visible: true; width: 360; height: 140
            property bool selected: false
            property string path: root
            property int jobs: 0
            readonly property bool allowed: entry.enabled
            Presentation { id: channel; selectedCount: win.selected ? 1 : 0 }
            SlowHost {
                id: host
                anchors.fill: parent
                Component.onCompleted: track(channel)
                Rectangle {
                    color: "#63519c"; width: parent.width; height: 5
                    scale: channel.value; transformOrigin: Item.Left
                }
                Text {
                    anchors.centerIn: parent
                    focus: true
                    text: "folder"
                    visible: win.path === win.root
                    Keys.onSpacePressed: {
                        win.selected = true
                        entry.forceActiveFocus()
                    }
                }
                Text {
                    id: entry
                    objectName: "entry"
                    enabled: win.selected
                    anchors.horizontalCenter: parent.horizontalCenter
                    y: 92
                    text: win.path === win.root ? "Open folder" : "source"
                    Keys.onReturnPressed: {
                        win.path = win.root + "/folder"
                        source.forceActiveFocus()
                    }
                }
                Text {
                    id: source
                    objectName: "source"
                    enabled: win.path !== win.root && !win.jobs
                    anchors.horizontalCenter: parent.horizontalCenter
                    y: 114
                    text: win.jobs ? "Submitted" : "F5"
                    Keys.onPressed: event => {
                        if (event.key === Qt.Key_F5) {
                            win.worker.submit(win.path)
                            win.jobs++
                            event.accepted = true
                        }
                    }
                }
            }
        }
    )",QUrl::fromLocalFile(QDir(argv[2]).filePath("Input.qml")));
    std::unique_ptr<QObject> window(example.createWithInitialProperties({
        {"worker",QVariant::fromValue(static_cast<QObject *>(&fixture))},{"root",fixture.root.path()}}));
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 3;
    }
    auto *host=win->findChild<SlowHost *>();
    auto *channel=win->findChild<MotionScalar *>();
    if (!host || !channel || win->property("allowed").toBool() || channel->active()) return 4;
    int finished=0;
    QObject::connect(host,&MotionHost::requestFinished,&app,[&]{ ++finished; });
    auto focused=[&](const char *name) {
        return win->activeFocusItem() && win->activeFocusItem()->objectName()==name;
    };
    QElapsedTimer wall;
    wall.start();
    QTest::keyClick(win,Qt::Key_Space);
    if (!win->property("allowed").toBool() || !focused("entry") || !channel->active()) return 5;
    auto next=[&](Qt::Key key) {
        QEventLoop loop;
        QTimer::singleShot(30,Qt::PreciseTimer,&loop,&QEventLoop::quit);
        loop.exec();
        QMetaObject::invokeMethod(win,"afterAnimating");
        const auto ms=wall.elapsed();
        const auto value=channel->value();
        qInfo() << key << ms << "ms, phase" << value << "finished" << finished;
        wall.restart();
        QTest::keyClick(win,key);
        return ms>=30 && value>0 && value<1 && channel->active() && !finished;
    };
    if (!next(Qt::Key_Return) || !focused("source")
        || win->property("path").toString()!=fixture.root.filePath("folder")) return 6;
    if (!next(Qt::Key_F5) || fixture.submitted!=1 || win->property("jobs").toInt()!=1) return 7;
    if (!fixture.pool.waitForDone(3000)) return 8;
    QFile result(fixture.root.filePath("copy"));
    if (!result.open(QIODevice::ReadOnly) || result.readAll()!="payload") return 9;
    if (!QTest::qWaitFor([&]{return finished==1;},6000) || channel->active() || channel->value()!=1
        || fixture.submitted!=1 || win->property("jobs").toInt()!=1 || warned) return 10;
    return 0;
}
#include "input.moc"
