#include "group.h"
#include <QAbstractListModel>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class Catalog : public QAbstractListModel {
    Q_OBJECT
public:
    using QAbstractListModel::QAbstractListModel;
    int rowCount(const QModelIndex &parent = {}) const override { return parent.isValid() ? 0 : 100000; }
    QHash<int,QByteArray> roleNames() const override { return {{Qt::UserRole,"identity"}}; }
    QVariant data(const QModelIndex &index,int role) const override {
        if (!index.isValid() || role!=Qt::UserRole) return {};
        ++reads;
        return QStringLiteral("object-%1").arg(100001+(index.row()^flip));
    }
    Q_INVOKABLE void reorder() {
        flip ^= 1;
        emit dataChanged(index(0),index(rowCount()-1),{Qt::UserRole});
    }
    mutable int reads = 0;
private:
    int flip = 0;
};

int main(int argc,char **argv) {
    QGuiApplication app(argc,argv);
    qmlRegisterType<Catalog>("Test.Catalog",1,0,"Catalog");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    const bool grid = app.arguments().contains("--grid");
    const int columns = grid ? 4 : 1;
    QByteArray scene = R"(
        import QtQuick
        import Test.Catalog
        import Hics.Motion 1.0
        Window {
            id: root
            visible: true; width: 400; height: 240
            readonly property int columns: 1
            readonly property int visibleCount: view.height/24 * columns
            property int first: 0
            property int recycled: 0
            property int parked: 0
            property bool stale: false
            readonly property int paths: motion.count
            readonly property int active: stage.activeCount
            readonly property int instantiated: motion.capture(view.contentItem).length
            function scroll(): void {
                view.positionViewAtIndex(first, ListView.Beginning)
                view.forceLayout()
            }
            function ready(): bool {
                const row = view.itemAtIndex(first)
                return view.count === 100000 && row && !row.pooled
                    && Math.abs(row.y-view.contentY)<0.1
                    && view.itemAtIndex(first+visibleCount-1) !== null
            }
            function reorder(): bool {
                const before = motion.capture(view.contentItem)
                catalog.reorder()
                view.forceLayout()
                const after = motion.capture(view.contentItem)
                if (!motion.apply(before, after, Qt.rect(0,view.contentY,width,height)))
                    return false
                for (let i=first; i<first+visibleCount; ++i) {
                    const row = view.itemAtIndex(i)
                    if (!row || row.pooled || (columns===1
                        ? Math.abs(row.frame.y-row.y)!==24 : Math.abs(row.frame.x-row.x)!==100))
                        return false
                }
                return true
            }
            Catalog { id: catalog }
            MotionHost {
                id: stage
                anchors.fill: parent
                MotionReflow { id: motion; host: stage; overscan: 48 }
                ListView {
                    id: view
                    anchors.fill: parent
                    model: catalog
                    reuseItems: true
                    cacheBuffer: 144
                    currentIndex: -1
                    delegate: MotionReflowRow {
                        id: row
                        required property string identity
                        motionKey: identity
                        generation: "1"
                        flow: motion
                        width: view.width/root.columns; height: 24
                        onPooledChanged: {
                            if (pooled) root.parked++
                            else {
                                root.recycled++
                                if (frame !== logicalRect) root.stale = true
                            }
                        }
                        Rectangle {
                            x: row.frame.x-row.x
                            y: row.frame.y-row.y
                            width: row.width; height: row.height
                            color: "navy"
                        }
                    }
                }
            }
        }
    )";
    if (grid) {
        scene.replace("columns: 1","columns: 4");
        scene.replace("ListView {","GridView { cellWidth: 100; cellHeight: 24");
        scene.replace("ListView.Beginning","GridView.Beginning");
    }
    example.setData(scene,QUrl("qrc:/virtual.qml"));
    std::unique_ptr<QQuickWindow> win(qobject_cast<QQuickWindow *>(example.create()));
    if (!win || !QTest::qWaitForWindowExposed(win.get())) { qWarning()<<example.errors(); return 1; }
    auto *model = win->findChild<Catalog *>();
    if (!model) return 2;
    auto prop = [&](const char *name) { return win->property(name).toInt(); };
    auto call = [&](const char *name) {
        bool ok = false;
        return QMetaObject::invokeMethod(win.get(),name,Q_RETURN_ARG(bool,ok)) && ok;
    };
    for (int first : {0,50000,100000-10*columns,24000,60000,0}) {
        const int height = first==24000 ? 480 : 240;
        win->resize(400,height);
        if (!QTest::qWaitFor([&]{return prop("visibleCount")==height/24*columns;},1500)) return 7;
        win->setProperty("first",first);
        if (!QMetaObject::invokeMethod(win.get(),"scroll")
            || !QTest::qWaitFor([&]{return call("ready");},1500)) return 3;
        QCoreApplication::sendPostedEvents(nullptr,QEvent::DeferredDelete);
        const auto groups = [&]{ return win->findChildren<MotionGroup *>().size(); };
        qInfo()<<"first"<<first<<"old"<<prop("paths")<<groups()<<"pooled/reused"<<prop("parked")<<prop("recycled");
        if (prop("paths") || prop("active") || groups() || prop("stale")) return 4;
        if (!call("reorder")) return 5;
        const int visible = win->height()/24*columns;
        qInfo()<<"visible/live/paths/groups/reads"<<visible<<prop("instantiated")<<prop("paths")<<groups()<<model->reads;
        if (prop("paths")<visible || prop("paths")>visible+4*columns || prop("paths")!=prop("active")
            || groups()!=prop("paths") || prop("instantiated")>visible+16*columns) return 6;
    }
    return warned || !prop("parked") || !prop("recycled") || !model->reads || model->reads>=100000;
}
#include "virtual.moc"
