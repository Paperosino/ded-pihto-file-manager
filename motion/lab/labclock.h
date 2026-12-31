#pragma once
#include "host.h"
#include <QQuickWindow>

// Lab-only time domain. All channels, including group paths, share a frame.
class LabClock : public MotionHost {
    Q_OBJECT
public:
    Q_INVOKABLE bool sampleFrame() {
        return window() && QMetaObject::invokeMethod(window(), "afterAnimating", Qt::DirectConnection);
    }
    Q_INVOKABLE bool capture(const QString &path, const QRectF &bounds);
    Q_INVOKABLE QString saveTrace(const QString &json);
    Q_INVOKABLE void pointer(QQuickItem *area, bool press);
    Q_INVOKABLE void loseGrab(QQuickItem *area) { if (area && area->window() == window()) area->ungrabMouse(); }
    Q_INVOKABLE void advance(int microseconds) {
        if (microseconds > 0) {
            now_ += std::chrono::microseconds(microseconds);
            if (window())
                window()->update();
        }
    }
protected:
    Time readTime() const override { return now_; }
    // FrameAnimation supplies the next tick only while playback is enabled.
    void scheduleUpdate() override {}
private:
    Time now_{};
};
