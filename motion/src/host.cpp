#include "host.h"
#include "value.h"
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

MotionHost::MotionHost(QQuickItem *parent) : QQuickItem(parent), layer_(new QQuickItem(this)) {
    layer_->setEnabled(false);
    layer_->setAcceptedMouseButtons(Qt::NoButton);
    layer_->setAcceptTouchEvents(false);
    layer_->setZ(1);
}

void MotionHost::setSnapshotsAllowed(bool allowed) {
    if (snapshotsAllowed_ == allowed)
        return;
    snapshotsAllowed_ = allowed;
    QPointer<MotionHost> guard(this);
    if (layer_)
        layer_->setVisible(allowed);
    if (guard)
        emit snapshotsAllowedChanged();
}

void MotionHost::geometryChange(const QRectF &geometry, const QRectF &previous) {
    QQuickItem::geometryChange(geometry, previous);
    if (layer_)
        layer_->setSize(geometry.size());
}

QVariantMap MotionHost::frameStats() const {
    return {{"frames", frames_}, {"intervalMs", intervalMs_}, {"sampledCount", sampledCount_},
            {"clockRegressions", regressions_}};
}

void MotionHost::notifyActivity() {
    if (closing_ || sampling_ || reportedActive_ == activeCount())
        return;
    reportedActive_ = activeCount();
    if (!reportedActive_)
        lastSample_.reset();
    emit activeCountChanged();
}

MotionHost::~MotionHost() {
    closing_ = true;
    disconnect(themeUpdate_);
    disconnect(themeRemoved_);
    // QQuickItem detaches from its window after the derived members are gone.
    disconnect(this, &QQuickItem::windowChanged, this, &MotionHost::bindWindow);
    sampling_ = true;
    delete driver_.data();
    const auto groups = groups_;
    for (auto group : groups)
        if (group)
            group->detach();
    const auto channels = channels_;
    for (auto channel : channels) {
        if (channel) {
            channel->host_.clear();
            if (channel->pending_) {
                channel->pending_ = false;
                record(channel->id_, QStringLiteral("Disposed"));
            }
        }
    }
    // A handler may have destroyed us inside deliver(). Its current receipt
    // was already removed. Drain the remaining outcomes while signals exist.
    sampling_ = false;
    delivering_ = false;
    deliver();
}

void MotionHost::record(QString id, QString result, MotionGroup *group) {
    ++completed_;
    if (history_.size() == 256)
        history_.removeFirst();
    history_.append({id, result});
    pendingReceipts_.append({id, result, group});
    deliver();
}

void MotionHost::deliver() {
    if (sampling_ || delivering_)
        return;
    delivering_ = true;
    QPointer<MotionHost> guard(this);
    while (!pendingReceipts_.isEmpty()) {
        const auto receipt = pendingReceipts_.takeFirst();
        emit requestFinished(receipt.id, receipt.result);
        if (receipt.group)
            emit receipt.group->finished(receipt.id, receipt.result);
        if (!guard)
            return;
    }
    delivering_ = false;
    notifyActivity();
}

QString MotionHost::outcome(const QString &id) const {
    for (auto it = history_.crbegin(); it != history_.crend(); ++it)
        if (it->first == id)
            return it->second;
    return {};
}

MotionHost::Time MotionHost::timestamp() {
    if (frameTime_)
        return *frameTime_;
    const auto now = readTime();
    if (lastTime_ && now < *lastTime_) {
        ++regressions_;
        return *lastTime_;
    }
    lastTime_ = now;
    return now;
}

void MotionHost::setPolicy(MotionPolicy::Mode mode) {
    if (mode < MotionPolicy::Full || mode > MotionPolicy::Off)
        return;
    requested_ = mode;
    resolvePolicy();
}

void MotionHost::setTheme(MotionTheme *theme) {
    if (theme == theme_)
        return;
    disconnect(themeUpdate_);
    disconnect(themeRemoved_);
    theme_ = theme;
    if (theme) {
        themeUpdate_ = connect(theme, &MotionTheme::changed, this, &MotionHost::resolvePolicy);
        themeRemoved_ = connect(theme, &QObject::destroyed, this, [this] {
            QPointer<MotionHost> guard(this);
            resolvePolicy();
            if (guard)
                emit themeChanged();
        });
    }
    QPointer<MotionHost> guard(this);
    resolvePolicy();
    if (guard)
        emit themeChanged();
}

void MotionHost::resolvePolicy() {
    const auto mode = theme_ ? std::max(requested_, theme_->effectiveRestriction()) : requested_;
    if (closing_ || mode == policy_)
        return;
    policy_ = mode;
    QPointer<MotionHost> guard(this);
    if (mode != MotionPolicy::Full)
        finishVisuals();
    if (guard && mode == policy_)
        emit policyChanged();
}

void MotionHost::finishVisuals() {
    if (closing_ || !activeCount())
        return;
    const auto channels = channels_;
    const auto groups = groups_;
    const auto now = timestamp();
    QPointer<MotionHost> guard(this);
    const bool sampling = sampling_;
    sampling_ = true;
    // Commit all targets before notifying observers. Handlers may reopen
    // motion, submit a new generation or destroy another channel.
    QList<QPointer<MotionScalar>> changedChannels;
    QList<QPointer<MotionGroup>> changedGroups;
    for (auto channel : channels) {
        if (channel && channel->pending_) {
            changedChannels.append(channel);
            channel->spring_.finish();
            channel->presented_ = channel->spring_.state();
            channel->complete(QStringLiteral("Skipped"));
        }
    }
    for (auto group : groups) {
        if (group && group->running()) {
            changedGroups.append(group);
            group->finish(now, QStringLiteral("Skipped"), false);
        }
    }
    for (auto channel : std::as_const(changedChannels)) {
        if (channel)
            emit channel->sampled();
        if (!guard)
            return;
    }
    for (auto group : std::as_const(changedGroups)) {
        if (group)
            emit group->changed();
        if (!guard)
            return;
    }
    sampling_ = sampling;
    deliver();
    if (guard && !sampling)
        requestFrame();
}

void MotionHost::begin(MotionScalar *channel, bool instant) {
    if (closing_)
        return;
    const auto previous = channel->pending_ ? channel->id_ : QString{};
    const auto current = QString::number(++issued_);
    channel->id_ = current;
    channel->pending_ = true;
    // Publish the replacement first. A handler can synchronously retarget or dispose it.
    QPointer<MotionScalar> guard(channel);
    QPointer<MotionHost> owner(this);
    if (!previous.isEmpty())
        record(previous, QStringLiteral("Superseded"));
    if (!owner || !guard || channel->id_ != current)
        return;
    emit channel->requestIdChanged();
    if (!owner || !guard || channel->id_ != current)
        return;
    if (policy_ == MotionPolicy::Reduced && qobject_cast<MotionOpacity *>(channel)) {
        channel->spring_.fadeOpacity();
        channel->presented_ = channel->spring_.state();
        if (!channel->active())
            channel->complete(QStringLiteral("Settled"));
    } else if (instant || policy_ != MotionPolicy::Full)
        channel->skip();
    else if (!channel->active())
        channel->complete(QStringLiteral("Settled"));
    if (owner)
        notifyActivity();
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
    if (!channel || channel->disposing_ || qmlEngine(channel) != qmlEngine(this))
        return false;
    if (channel->host_)
        return channel->host_ == this;
    // The empty scope is reserved for standalone, non-model scalars.
    return insert(channel, {{}, {}, QString::number(++nextLocal_), "1", "scalar"});
}

MotionScalar *MotionHost::lookup(const QString &scope, const QString &containerId,
                                 const QString &objectId, const QString &generation,
                                 const QString &group) const {
    if (scope.isEmpty())
        return nullptr;
    return channels_.value({scope, containerId, objectId, generation, group});
}

bool MotionHost::trackKeyed(MotionScalar *channel, const QString &scope,
                            const QString &containerId, const QString &objectId,
                            const QString &generation, const QString &group) {
    if (!channel || channel->disposing_ || qmlEngine(channel) != qmlEngine(this) || scope.isEmpty()
        || containerId.isEmpty() || objectId.isEmpty() || generation.isEmpty() || group.isEmpty())
        return false;
    return insert(channel, {scope, containerId, objectId, generation, group});
}

bool MotionHost::insert(MotionScalar *channel, const Key &key) {
    if (closing_)
        return false;
    const auto existing = channels_.constFind(key);
    if (existing != channels_.cend())
        return existing.value() == channel;
    if (channel->host_)
        return false;
    const auto now = timestamp();
    channel->spring_.rebaseTime(now);
    channel->deadline_.restart(now);
    channel->host_ = this;
    channels_.insert(key, channel);
    connect(channel, &MotionScalar::targetChanged, this, &MotionHost::requestFrame);
    connect(channel, &QObject::destroyed, this, [this, key] {
        channels_.remove(key);
    });
    QPointer<MotionHost> guard(this);
    QPointer<MotionScalar> live(channel);
    if (auto *value = qobject_cast<MotionValue *>(channel))
        value->follow(this);
    if (!guard || !live)
        return false;
    requestFrame();
    if (channel->active() && !channel->pending_)
        begin(channel);
    return true;
}

bool MotionHost::trackGroup(MotionGroup *group) {
    if (closing_ || !group || qmlEngine(group) != qmlEngine(this))
        return false;
    if (group->owner_)
        return group->owner_ == this;
    const auto now = timestamp();
    for (auto &part : group->parts_)
        part.rebaseTime(now);
    group->owner_ = this;
    groups_.append(group);
    connect(group, &QObject::destroyed, this, [this] {
        groups_.removeIf([](auto p) { return !p; });
    });
    return true;
}

void MotionHost::requestFrame() {
    if (policy_ != MotionPolicy::Off && !sampling_ && attached() && window() && window()->isVisible()
        && (std::any_of(groups_.cbegin(), groups_.cend(), [](auto g) { return g && g->running(); })
            || std::any_of(channels_.cbegin(), channels_.cend(), [](auto p) { return p && p->active(); })))
        scheduleUpdate();
}

void MotionHost::scheduleUpdate() {
    window()->update();
}

void MotionHost::tick() {
    if (sampling_ || !window() || !window()->isVisible())
        return;
    sampling_ = true;
    const auto snapshot = channels_;
    const QPointer<QObject> original = driver_;
    QPointer<MotionHost> guard(this);
    const auto now = timestamp();
    const int count = activeCount();
    if (count) {
        intervalMs_ = lastSample_ ? std::chrono::duration<double, std::milli>(now - *lastSample_).count() : 0;
        lastSample_ = now;
        sampledCount_ = count;
        ++frames_;
    }
    frameTime_ = now;
    if (count) {
        emit beforeMotionSample();
        if (!guard)
            return;
    }
    const auto groups = groups_;
    for (auto group : groups) {
        if (!original)
            break;
        if (group)
            group->sample(now);
        if (!guard)
            return;
    }
    for (const auto &channel : snapshot) {
        if (!original)
            break;
        if (channel)
            channel->sampleAt(now);
        if (!guard)
            return;
    }
    frameTime_.reset();
    sampling_ = false;
    deliver();
    if (guard && count)
        emit frameStatsChanged();
    if (guard)
        requestFrame();
}

#include "host.moc"
