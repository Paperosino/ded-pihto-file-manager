#include <QDBusConnection>
#include <QDBusMessage>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QSignalSpy>
#include <QTimer>
#include <QTest>
#include <memory>

static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static std::unique_ptr<QSignalSpy> left, right, drives;
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto find = [w](const char *name) { return w->findChild<QObject *>(name); };
            auto *m = find("folderModel");
            auto *s = find("folderModelSecondary");
            auto *storage = find("storageModel");
            auto *dialog = find("storageDialog");
            auto ready = [](QObject *obj) {
                return obj && !obj->property("busy").toBool() &&
                       !obj->property("refreshing").toBool() &&
                       obj->property("totalCount").toInt() > 0;
            };
            static int tick = 0;
            if (++tick % 12 == 0) fprintf(stderr, "resume step=%d primary=%d secondary=%d storage=%d dialog=%d signals=%lld/%lld/%lld\n", step, ready(m), ready(s), !!storage, !!dialog, (long long)(left ? left->size() : -1), (long long)(right ? right->size() : -1), (long long)(drives ? drives->size() : -1));
            if (!ready(m)) continue;
            if (step > 1 && (!storage || !dialog || storage->property("busy").toBool())) continue;
            auto send = [](bool sleeping) {
                auto msg = QDBusMessage::createSignal("/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager", "PrepareForSleep");
                msg << sleeping;
                if (!QDBusConnection::systemBus().send(msg)) std::exit(41);
            };
            switch (step) {
            case 0:
                if (!QDBusConnection::systemBus().registerService("org.freedesktop.login1")) std::exit(42);
                if (!QMetaObject::invokeMethod(w, "toggleSplit")) std::exit(43);
                break;
            case 1:
                if (!ready(s)) return;
                {
                    auto *places = find("widePlacesSidebar");
                    auto *button = places ? places->findChild<QQuickItem *>("storageButton") : nullptr;
                    if (dialog || storage || !button || !button->isVisible()) std::exit(44);
                    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                                      button->mapToScene(button->boundingRect().center()).toPoint());
                }
                break;
            case 2:
                if (!dialog->property("opened").toBool() || !ready(s)) return;
                left = std::make_unique<QSignalSpy>(m, SIGNAL(refreshApplied()));
                right = std::make_unique<QSignalSpy>(s, SIGNAL(refreshApplied()));
                drives = std::make_unique<QSignalSpy>(storage, SIGNAL(busyChanged()));
                if (!left->isValid() || !right->isValid() || !drives->isValid()) std::exit(45);
                send(true);
                break;
            case 3:
                if (!left->empty() || !right->empty() || !drives->empty()) std::exit(46);
                send(false);
                break;
            case 4:
                if (left->empty() || right->empty() || drives->size() < 2) return;
                fprintf(stderr, "PASS resume refreshed both directories and mounted devices\n");
                left.reset(); right.reset(); drives.reset();
                QCoreApplication::quit();
                break;
            }
            ++step;
            return;
        }
    });
    timer->start(250);
}
Q_COREAPP_STARTUP_FUNCTION(run)
