#include <QCoreApplication>
#include <QFileInfo>
#include <QQuickWindow>
#include <QTimer>
class Observer : public QObject {
  public:
    using QObject::QObject;

  private:
    bool found = false;
    bool eventFilter(QObject *o, QEvent *e) override {
        if (found || e->type() != QEvent::Show)
            return false;
        auto w = qobject_cast<QQuickWindow *>(o);
        if (!w)
            return false;
        found = true;
        connect(
            w, &QQuickWindow::beforeSynchronizing, this,
            [] {
                const QString dir = qEnvironmentVariable("XDG_RUNTIME_DIR") + "/hics-fm/";
                for (auto name : qEnvironmentVariable("MARKERS").split(':'))
                    if (!QFileInfo::exists(dir + name)) {
                        fprintf(stderr, "FAIL cleanup before first swap\n");
                        return;
                    }
                fprintf(stderr, "PASS intact before first swap\n");
            },
            Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
        auto timer = new QTimer(this);
        connect(timer, &QTimer::timeout, this, [timer] {
            const QString dir = qEnvironmentVariable("XDG_RUNTIME_DIR") + "/hics-fm/";
            int i = 0;
            for (auto name : qEnvironmentVariable("MARKERS").split(':')) {
                if (QFileInfo::exists(dir + name) != (i++ >= 4))
                    return;
            }
            timer->stop();
            fprintf(stderr, "PASS stale removed and locked preserved\n");
            QCoreApplication::quit();
        });
        connect(
            w, &QQuickWindow::frameSwapped, this, [timer] { timer->start(25); },
            Qt::SingleShotConnection);
        return false;
    }
};
static void install() {
    qApp->installEventFilter(new Observer(qApp));
    qunsetenv("LD_PRELOAD");
}
Q_COREAPP_STARTUP_FUNCTION(install)
