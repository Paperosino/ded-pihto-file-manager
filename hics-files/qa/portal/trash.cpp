#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QTest>

static void driveTrash() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        for (auto window: QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow*>(window);
            if (!w || !w->isVisible()) continue;
            auto model = w->findChild<QObject*>("folderModel");
            auto view = w->findChild<QQuickItem*>("folderView");
            if (!model || !view || model->property("busy").toBool() ||
                model->property("trashing").toBool()) continue;
            if (step == 0) {
                if (model->property("count").toInt() != 1) return;
                view->forceActiveFocus();
                QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
                ++step;
                return;
            }
            if (step == 1) {
                if (view->property("selectionCount").toInt() != 1) return;
                QTest::keyClick(w,Qt::Key_Delete);
                ++step;
                return;
            }
            auto label = w->findChild<QQuickItem*>("trashErrorLabel");
            const auto reason = label && label->isVisible() ? label->property("text").toString() : QString();
            if (reason.isEmpty() && model->property("count").toInt() != 0) return;
            if (qEnvironmentVariable("CASE") == "lost" &&
                (reason.isEmpty() || model->property("count").toInt() != 0)) return;
            if (!w->grabWindow().save(qEnvironmentVariable("FRAME"))) { QCoreApplication::exit(13); return; }
            fprintf(stderr,"trash result %d %s\n",model->property("count").toInt(),qPrintable(reason));
            QCoreApplication::quit();
            return;
        }
    });
    timer->start(180);
}
Q_COREAPP_STARTUP_FUNCTION(driveTrash)
