// The daemon finishes a transfer inside Notify, before returning its reply.
// A fresh Notify on the same connection fences all preceding CloseNotification calls.
#include "desktop_progress.h"
#include <QDBusConnection>
#include <QDBusServiceWatcher>
#include <QGuiApplication>
#include <QVariantMap>

class Daemon final : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.Notifications")
public:
    hics::DesktopProgress job{this};
    QList<uint> closed;
    int calls = 0;
    uint replacement = 0;

public slots:
    void CloseNotification(uint id) { closed.append(id); }

    uint Notify(QString, uint previous, QString, QString, QString, QStringList, QVariantMap, int)
    {
        if (job.findChildren<QDBusServiceWatcher*>().size() != 1)
            qFatal("expected one owner watch across transfers");
        switch (++calls) {
        case 1:
            if (previous) qFatal("unexpected initial ID");
            return 731;
        case 2:
            if (previous != 731) qFatal("not a replacement");
            job.update(false, 1, {}, {});
            job.update(true, 0, "test", "next");
            return replacement;
        case 3: {
            QList<uint> expected{731};
            if (replacement != 731) expected.append(replacement);
            if (previous || closed != expected) {
                fprintf(stderr, "unexpected cleanup: %s\n", qPrintable(QDebug::toString(closed)));
                QCoreApplication::exit(4);
                return 0;
            }
            QCoreApplication::quit();
            return 733;
        }
        default: qFatal("unexpected notification");
        }
    }
};

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    Daemon daemon;
    daemon.replacement = app.arguments().at(1).toUInt();
    auto peer = QDBusConnection::connectToBus(QDBusConnection::SessionBus, "daemon");
    if (!peer.registerService("org.freedesktop.Notifications") ||
        !peer.registerObject("/org/freedesktop/Notifications", &daemon, QDBusConnection::ExportAllSlots))
        return 2;
    daemon.job.update(true, 0, "test", "first");
    if (daemon.job.findChild<QDBusServiceWatcher*>())
        qFatal("owner watch installed before progress publication");
    QTimer::singleShot(12000, &app, [] { QCoreApplication::exit(3); });
    return app.exec();
}
#include "late.moc"
