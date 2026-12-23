#include <QFile>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QMimeData>
#include <QDropEvent>
#include <QJsonDocument>
#include <QJsonObject>

static void drive() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer,&QTimer::timeout,timer,[] {
        static int step = 0;
        static int ticks = 0;
        if (++ticks > 45) { fprintf(stderr,"timeout step=%d\n",step); QCoreApplication::exit(13); return; }
        static QMimeData mime;
#if QT_VERSION >= QT_VERSION_CHECK(6,16,0)
        static QPointF point;
#else
        static QPoint point;
#endif
        for (auto window: QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow*>(window);
            if (!w || !w->isVisible()) continue;
            auto area = w->findChild<QQuickItem*>("fileDropTarget");
            auto job = w->findChild<QObject*>("copyJob");

            if (!job || (!step && (!area || !area->isVisible() || !area->isEnabled()))) continue;
            auto actions = Qt::CopyAction | Qt::MoveAction;
            if (!step) {
                auto model = w->findChild<QObject*>("folderModel");
                if (!model || model->property("busy").toBool() || model->property("refreshing").toBool() || model->property("location").toString().isEmpty()) continue;
                if (area->width()<50 || area->height()<50) continue;
                point=area->mapToScene(area->boundingRect().center()).toPoint();
                if (QFile::exists(qEnvironmentVariable("OUT")+"/source/a b.txt")) { QCoreApplication::exit(17); return; }
                mime.setData("application/vnd.portal.filetransfer",qgetenv("KEY"));
                mime.setUrls({QUrl(qEnvironmentVariable("DECOY"))});
                QDragEnterEvent enter(point,actions,&mime,Qt::LeftButton,Qt::ShiftModifier);
                QCoreApplication::sendEvent(w,&enter);
                QDragMoveEvent move(point,actions,&mime,Qt::LeftButton,Qt::ShiftModifier);
                QCoreApplication::sendEvent(w,&move);
                ++step;
                return;
            }
            if (step==1) {
                if (ticks==10 && area) fprintf(stderr,"drop reason=%s contains=%d\n",qPrintable(area->property("reason").toString()),area->property("containsDrag").toBool());
                if (!area || area->property("capture").toString().isEmpty()) return;
                QDropEvent drop(point,actions,&mime,Qt::LeftButton,Qt::ShiftModifier);
                QCoreApplication::sendEvent(w,&drop);
                if (!drop.isAccepted() || drop.dropAction()!=Qt::CopyAction) {QCoreApplication::exit(11); return;}
                ++step;
                return;
            }
            if (job->property("busy").toBool()) return;
            auto report = QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
            const auto mode=qEnvironmentVariable("MODE");
            if (step==3) {
                QCoreApplication::exit(job->property("reportError").toBool()?16:0);
                return;
            }
            bool ok = (mode=="copy" || mode=="collision" || mode=="undo") ? report["copied"].toInt()==2 && job->property("canUndo").toBool()
                                    : !report["error"].toString().isEmpty() && !job->property("canUndo").toBool();
            if (!ok) fprintf(stderr,"FileTransfer wrong report: %s\n", QJsonDocument(report).toJson(QJsonDocument::Compact).constData());
            if (!w->grabWindow().save(qEnvironmentVariable("OUT")+"/"+mode+".png")) ok=false;
            if (mode=="undo" && ok) {
                ++step;
                if (!QMetaObject::invokeMethod(job,"undoCopy")) QCoreApplication::exit(15);
                return;
            }
            QCoreApplication::exit(ok?0:12);
            return;
        }
    });
    timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(drive)
