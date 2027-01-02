#pragma once

#include <QElapsedTimer>
#include <QQuickItem>
#include <QQuickWindow>
#include <atomic>
#include <cstdio>

// Each isolated probe dispatches exactly one operation. Read QML on the GUI
// thread only; frameSwapped can arrive on the rendering thread.
struct ProgressFrame {
    QElapsedTimer clock;
    qint64 ready = 0;
    std::atomic<qint64> swapped{0};

    template<class Find>
    void start(QQuickWindow *window, Find find, const char *label, const char *button,
               const QString &expected, const char *statusProperty = "text") {
        clock.start();
        QObject::connect(window, &QQuickWindow::afterAnimating, window,
                         [this, window, find, label, button, expected, statusProperty] {
            if (ready) return;
            auto status = find(label);
            auto stop = find(button);
            auto shown = [window](QQuickItem *item) {
                return item && item->isVisible() && item->opacity() > 0 && !item->boundingRect().isEmpty()
                    && window->contentItem()->boundingRect().contains(
                        item->mapToScene(item->boundingRect().center()));
            };
            if (!shown(status) || !shown(stop) || !stop->isEnabled()
                || status->property(statusProperty).toString() != expected) return;
            ready = clock.nsecsElapsed();
            QObject::connect(window, &QQuickWindow::frameSwapped, window, [this] {
                swapped.store(clock.nsecsElapsed());
            }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
        });
    }

    bool heldPastDeadline() const {
        if (clock.nsecsElapsed() <= 200000000) return false;
        const auto frame = swapped.load();
        if (ready <= 0 || ready > frame || frame > 200000000)
            qFatal("missing or late cancellation frame ready_ns=%lld frame_ns=%lld",
                   static_cast<long long>(ready), static_cast<long long>(frame));
        return true;
    }

    void report(const char *route, const char *action) const {
        std::fprintf(stderr, "UX003 %s %s ready_ns=%lld frame_ns=%lld\n", route, action,
                     static_cast<long long>(ready), static_cast<long long>(swapped.load()));
    }
};
