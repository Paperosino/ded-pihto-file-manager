#pragma once
#include <QQuickWindow>
#include <QQuickItem>

// Only explicit HM-PRF-008 runs select a policy. Check the actual host, not
// just the requested environment flag, once per observed application window.
inline void checkMotionMode(QQuickWindow *window) {
    const auto mode = qgetenv("HICS_BENCH_MOTION");
    if (mode.isEmpty()) return;
    if (mode != "Full" && mode != "Off") qFatal("Unknown benchmark Motion mode");
    const auto duration = window->property("motionDuration");
    if (!duration.isValid() || (duration.toInt() == 0) != (mode == "Off"))
        qFatal("Wrong Motion duration for %s", mode.constData());
    int hosts = 0;
    for (auto *item : window->findChildren<QQuickItem *>()) {
        if (!item->inherits("MotionHost") || !item->property("attached").toBool()) continue;
        ++hosts;
        bool ok = false;
        int policy = item->property("policy").toInt(&ok);
        if (!ok || policy != (mode == "Off" ? 2 : 0))
            qFatal("Wrong MotionHost policy %d for %s", policy, mode.constData());
    }
    if (hosts != 1) qFatal("Expected one attached MotionHost, observed %d", hosts);
}
