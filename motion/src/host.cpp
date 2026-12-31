#include "host.h"
#include <QQmlEngine>
#include <QQuickWindow>
#include <algorithm>

namespace {
// Window ownership also covers destruction of a scene before its QML engine.
class WindowFrames final : public QObject {
    Q_OBJECT
public:
    using QObject::QObject;
};
}

MotionHost::~MotionHost() {
    delete driver_.data();
}

void MotionHost::componentComplete() {
    QQuickItem::componentComplete();
    connect(this, &QQuickItem::windowChanged, this, &MotionHost::bindWindow);
    bindWindow(window());
}

void MotionHost::bindWindow(QQuickWindow *next) {
    const bool wasAttached = attached();
    delete driver_.data();
    if (next) {
        if (next->findChild<WindowFrames *>(Qt::FindDirectChildrenOnly)) {
            qWarning("MotionHost already attached to this window");
        } else if (qmlEngine(next) && qmlEngine(next) != qmlEngine(this)) {
            qWarning("MotionHost cannot cross QML engines");
        } else {
            auto *frames = new WindowFrames(next);
            driver_ = frames;
            connect(next, &QQuickWindow::afterAnimating, frames, [this] { tick(); });
            connect(next, &QWindow::visibleChanged, frames, [this] { requestFrame(); });
            requestFrame();
        }
    }
    if (attached() != wasAttached)
        emit attachedChanged();
}

bool MotionHost::track(MotionScalar *channel) {
    if (!channel || qmlEngine(channel) != qmlEngine(this))
        return false;
    if (channels_.contains(channel))
        return true;
    if (channel->host_)
        return false;
    channel->host_ = this;
    channels_.append(channel);
    connect(channel, &MotionScalar::targetChanged, this, &MotionHost::requestFrame);
    connect(channel, &QObject::destroyed, this, [this, channel] {
        channels_.removeIf([channel](auto p) { return !p || p == channel; });
    });
    requestFrame();
    return true;
}

void MotionHost::requestFrame() {
    if (!sampling_ && attached() && window() && window()->isVisible()
        && std::any_of(channels_.cbegin(), channels_.cend(), [](auto p) { return p && p->active(); }))
        window()->update();
}

void MotionHost::tick() {
    if (sampling_ || !window() || !window()->isVisible())
        return;
    sampling_ = true;
    const auto snapshot = channels_;
    const QPointer<QObject> original = driver_;
    QPointer<MotionHost> guard(this);
    for (const auto &channel : snapshot) {
        if (!original)
            break;
        if (channel)
            channel->sample();
        if (!guard)
            return;
    }
    sampling_ = false;
    requestFrame();
}

#include "host.moc"
