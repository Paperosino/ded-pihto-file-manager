#include <QElapsedTimer>
#include <QFile>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QTest>

static void driveTrash() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static QElapsedTimer cancellation;
        const auto mode = qEnvironmentVariable("CASE");
        const auto folder = qEnvironmentVariable("TRASH_FOLDER");
        const int rows = mode == "cancel-batch" ? 2 : 1;
        for (auto window: QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow*>(window);
            if (!w || !w->isVisible()) continue;
            auto model = w->findChild<QObject*>("folderModel");
            auto view = w->findChild<QQuickItem*>("folderView");
            if (!model || !view || model->property("busy").toBool()) continue;
            if (model->property("trashing").toBool()) {
                if (step == 2 && mode.startsWith("cancel") && !cancellation.isValid()
                    && QFile::exists(qEnvironmentVariable("DISPATCHED"))) {
                    auto button = w->findChild<QQuickItem*>("cancelMutation");
                    if (!button || !button->isVisible()) return;
                    cancellation.start();
                    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                                      button->mapToScene(button->boundingRect().center()).toPoint());
                }
                return;
            }
            if (!folder.isEmpty() && !view->property("activeLocation").toString().endsWith(folder)) {
                static bool opened = false;
                if (!opened) opened = QMetaObject::invokeMethod(model,"openDirectory",Q_ARG(QString,folder));
                return;
            }
            if (step == 0) {
                if (model->property("count").toInt() != rows) return;
                view->forceActiveFocus();
                QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
                ++step;
                return;
            }
            if (step == 1) {
                if (view->property("selectionCount").toInt() != rows) return;
                QTest::keyClick(w,Qt::Key_Delete);
                ++step;
                return;
            }
            auto label = w->findChild<QQuickItem*>("trashErrorLabel");
            const auto reason = label && label->isVisible() ? label->property("text").toString() : QString();
            if (reason.isEmpty() && model->property("count").toInt() != 0) return;
            if ((mode == "lost" || mode == "cancel-moved") &&
                (reason.isEmpty() || model->property("count").toInt() != 0)) return;
            if (mode.startsWith("cancel")) {
                if (!cancellation.isValid() || cancellation.elapsed() > 1000 ||
                    model->property("count").toInt() != rows - int(mode == "cancel-moved")) {
                    QCoreApplication::exit(14);
                    return;
                }
                fprintf(stderr,"cancel response %lld ms\n",static_cast<long long>(cancellation.elapsed()));
            }
            if (!folder.isEmpty()) {
                const bool hidden = mode == "hidden";
                auto state = view->findChild<QQuickItem*>("emptyState");
                if (!reason.isEmpty() || !state || !state->isVisible() ||
                    model->property("totalCount").toInt() != int(hidden) ||
                    state->property("action").toString() != (hidden ? "hidden" : "create") ||
                    state->property("reason").toString() != (hidden ? QStringLiteral("Все объекты скрыты")
                                                                    : QStringLiteral("Папка пуста"))) return;
            }
            if (!w->grabWindow().save(qEnvironmentVariable("FRAME"))) { QCoreApplication::exit(13); return; }
            fprintf(stderr,"trash result %d %s\n",model->property("count").toInt(),qPrintable(reason));
            QCoreApplication::quit();
            return;
        }
    });
    timer->start(180);
}
Q_COREAPP_STARTUP_FUNCTION(driveTrash)
