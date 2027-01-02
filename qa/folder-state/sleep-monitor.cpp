#include "desktop_progress.h"
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QElapsedTimer>
#include <QTimer>
#include <unistd.h>
#include "inhibitor.inc"

// Drive the product monitor on a private bus. Intentionally hold checkpoint
// acknowledgement across a resume and a second sleep.
int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    LoginPeer peer;
    if (!peer.start()) return 2;
    hics::SleepMonitor monitor(&app);
    int first=0, second=0, resumes=0, step=0;
    QElapsedTimer bounded;
    QObject::connect(&monitor, &hics::SleepMonitor::suspending, [&](int cycle) {
        if (!first) first=cycle;
        else if (!second) second=cycle;
        else if (step!=6) std::_Exit(3);
    });
    QObject::connect(&monitor, &hics::SleepMonitor::resumed, [&] { ++resumes; });
    auto send=[&](bool value) {
        auto msg=QDBusMessage::createSignal("/org/freedesktop/login1",
            "org.freedesktop.login1.Manager","PrepareForSleep");
        msg << value;
        if (!peer.bus.send(msg)) std::_Exit(4);
    };
    QTimer::singleShot(10000,&app,[&] { app.exit(20+step); });
    QTimer drive;
    QObject::connect(&drive,&QTimer::timeout,[&] {
        switch (step) {
        case 0:
            if (!peer.held()) return;
            send(true);
            send(true);
            break;
        case 1:
            if (!first) return;
            if (second || !peer.held()) std::_Exit(5);
            send(false);
            send(false);
            break;
        case 2:
            if (peer.count!=2 || !peer.held()) return;
            if (resumes!=1 || second) std::_Exit(6);
            send(true);
            break;
        case 3:
            if (!second) return;
            if (first==second || !peer.held()) std::_Exit(7);
            monitor.checkpointReady(first);
            if (!peer.held()) std::_Exit(8);
            monitor.checkpointReady(second);
            break;
        case 4:
            if (peer.held()) return;
            send(false);
            break;
        case 5:
            if (peer.count!=3 || !peer.held()) return;
            if (resumes!=2) std::_Exit(9);
            bounded.start();
            send(true);
            break;
        case 6:
            if (peer.held()) return;
            if (!bounded.isValid() || bounded.elapsed()<3000 || bounded.elapsed()>5500) std::_Exit(10);
            puts("PASS login1 stale acknowledgement, duplicate events and bounded release");
            app.quit();
            return;
        }
        ++step;
    });
    drive.start(20);
    return app.exec();
}
