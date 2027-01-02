#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QClipboard>
#include <QMimeData>
#include <QTimer>
#include <QTest>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlContext>
#include <QQmlEngine>

static void pasteProbe() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static int ticks = 0;
        if (++ticks > 120) {
            fprintf(stderr,"paste timeout at step %d\n",step);
            QCoreApplication::exit(19); return;
        }
        auto w = qobject_cast<QQuickWindow*>(QGuiApplication::focusWindow());
        if (!w || !w->isVisible()) return;
        auto model = w->findChild<QObject*>("folderModel");
        auto job = w->findChild<QObject*>("copyJob");
        auto view = w->findChild<QQuickItem*>("folderView");
        if (!model || !job || !view || model->property("busy").toBool() ||
            model->property("refreshing").toBool() || model->property("location").toString().isEmpty()) return;
        const auto mode = qgetenv("CASE");
        if (!step) {
            const auto mime = QGuiApplication::clipboard()->mimeData();
            if (!mime || !mime->hasFormat(mode=="legacy" ? "application/vnd.portal.files" : "application/vnd.portal.filetransfer")) return;
            fprintf(stderr,"offer %s %s\n",mode.constData(),qPrintable(mime->formats().join(",")));
            auto context = QQmlEngine::contextForObject(view);
            auto reader = context->contextProperty("fileClipboardReader").value<QObject*>();
            if (!reader || (mode!="legacy" && !reader->property("offersFiles").toBool())) { QCoreApplication::exit(14); return; }
            step = 1;
            if (mode=="move" || mode=="copy" || mode=="link") {
                if (!QMetaObject::invokeMethod(view,"pasteAsRequested",Q_ARG(QString,QString::fromLatin1(mode))))
                    QCoreApplication::exit(18);
            } else if (mode == "button") {
                auto button = w->findChild<QQuickItem*>("pasteFilesButton");
                if (!button || !button->isVisible() || !button->isEnabled()) {QCoreApplication::exit(15);return;}
                auto point = button->mapToScene(button->boundingRect().center()).toPoint();
                QTest::mouseMove(w,point);
                QTest::mouseClick(w,Qt::LeftButton,Qt::NoModifier,point);
            } else {
                view->forceActiveFocus();
                if (mode=="folder") {
                    QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
                    QTest::keyClick(w,Qt::Key_V,Qt::ControlModifier | Qt::ShiftModifier);
                } else QTest::keyClick(w,Qt::Key_V,Qt::ControlModifier);
            }
            return;
        }
        auto label = w->findChild<QQuickItem*>("trashErrorLabel");
        if (label && label->isVisible()) {
            fprintf(stderr,"clipboard refusal: %s\n",qPrintable(label->property("text").toString()));
            const auto text=label->property("text").toString();
            const auto expected = (mode=="move" || mode=="link") ? QStringLiteral("только копировать")
                : mode=="stock" ? QStringLiteral("поддержки системного буфера")
                : mode=="legacy" ? QStringLiteral("портал документов")
                : QStringLiteral("Ключ передачи документов");
            const auto output = qEnvironmentVariable("OUT")+"/"+QString::fromLatin1(mode)+".png";
            const bool ok = text.contains(expected) && !job->property("busy").toBool() &&
                !job->property("canUndo").toBool() && w->grabWindow().save(output);
            QCoreApplication::exit(ok?0:17); return;
        }
        if (job->property("busy").toBool()) return;
        auto report = QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
        if (report.isEmpty() || report["phase"].toInt()<3) return;
        const bool ok = (mode=="keyboard" || mode=="copy" || mode=="button" || mode=="folder") &&
            report["copied"].toInt()==1 && job->property("canUndo").toBool();
        if (!ok) fprintf(stderr,"unexpected paste result %s\n",qPrintable(report["error"].toString()));
        const auto output = qEnvironmentVariable("OUT")+"/"+QString::fromLatin1(mode)+".png";
        QCoreApplication::exit(ok && w->grabWindow().save(output) ? 0 : 16);
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(pasteProbe)
