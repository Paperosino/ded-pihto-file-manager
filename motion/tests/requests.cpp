#include "host.h"
#include <QGuiApplication>
#include <QTimer>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QHash<QString, QString> receipts;
    bool duplicate = false;
    auto host = std::make_unique<MotionHost>();
    MotionScalar scalar;
    QObject::connect(host.get(), &MotionHost::requestFinished, &app,
                     [&](const QString &id, const QString &result) {
        duplicate |= receipts.contains(id);
        receipts.insert(id, result);
    });
    if (!host->track(&scalar))
        return 1;
    for (int i = 0; i <= 100; ++i) {
        scalar.setTarget(i % 2 ? 0.25 : 0.75);
        if (scalar.requestId() != QString::number(i + 1) || receipts.size() != i)
            return 2;
    }
    for (int i = 1; i <= 100; ++i) {
        const auto id = QString::number(i);
        if (receipts.value(id) != "Superseded" || host->outcome(id) != "Superseded")
            return 3;
    }
    int signalsSeen = 0;
    QObject::connect(&scalar, &MotionScalar::requestIdChanged, &app, [&] { ++signalsSeen; });
    QObject::connect(&scalar, &MotionScalar::targetChanged, &app, [&] { ++signalsSeen; });
    QObject::connect(&scalar, &MotionScalar::sampled, &app, [&] { ++signalsSeen; });
    bool checked = false;
    QTimer tick;
    QObject::connect(&tick, &QTimer::timeout, &app, [&] {
        scalar.sample();
        if (!checked && scalar.velocity() != 0) {
            const double speed = scalar.velocity();
            const int baseline = signalsSeen;
            for (int i = 0; i < 120; ++i) {
                scalar.setTarget(0.75);
                scalar.setTarget(i % 2 ? 0.752 : 0.748);
            }
            if (scalar.requestId() != "101" || host->issuedCount() != "101"
                || scalar.velocity() != speed || signalsSeen != baseline)
                return app.exit(13);
            checked = true;
        }
        if (!scalar.active())
            app.quit();
    });
    tick.start(10);
    QTimer::singleShot(3000, &app, [&] { app.exit(4); });
    if (app.exec() || !checked || scalar.value() != 0.75 || receipts.value("101") != "Settled")
        return 5;
    scalar.setTarget(0.5);
    scalar.cancel();
    scalar.cancel();
    scalar.setTarget(0.25);
    scalar.skip();
    scalar.cancel();
    if (receipts.value("102") != "Cancelled" || receipts.value("103") != "Skipped"
        || scalar.active() || scalar.value() != 0.25 || scalar.velocity())
        return 6;
    {
        MotionScalar transient;
        transient.setTarget(1);
        if (!host->track(&transient) || transient.requestId() != "104")
            return 7;
    }
    if (host->outcome("104") != "Disposed" || receipts.value("104") != "Disposed")
        return 8;
    QObject::connect(host.get(), &MotionHost::requestFinished, &app,
                     [&](const QString &id, const QString &) {
        if (id == "105")
            scalar.setTarget(0.9);
    });
    scalar.setTarget(0.8);
    scalar.setTarget(0.6);
    if (scalar.requestId() != "107" || host->outcome("105") != "Superseded"
        || host->outcome("106") != "Superseded" || scalar.target() != 0.9
        || host->issuedCount() != "107" || host->completedCount() != "106")
        return 9;
    host.reset();
    if (duplicate || receipts.size() != 107 || receipts.value("107") != "Disposed")
        return 10;
    MotionHost bounded;
    if (!bounded.track(&scalar))
        return 11;
    for (int i = 0; i < 300; ++i)
        scalar.setTarget(i % 2 ? 0.2 : 0.7);
    scalar.skip();
    if (bounded.issuedCount() != "301" || bounded.completedCount() != "301"
        || !bounded.outcome("45").isEmpty() || bounded.outcome("46") != "Superseded"
        || bounded.outcome("301") != "Skipped")
        return 12;
    qInfo() << "100 replacements, 107 unique receipts, five outcomes, bounded history";
}
