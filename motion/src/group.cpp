#include "group.h"
#include "host.h"
#include <QDebug>
#include <cmath>
#include <algorithm>
#include <limits>

using hics::motion::Clock;

static constexpr const char *names[] = {"geometry", "mask", "background", "text", "actions"};

MotionGroup::MotionGroup(QObject *parent)
    : QObject(parent), parts_{Spring({}), Spring({}), Spring({}), Spring({}), Spring({})} {
    publish(Clock::now());
}

MotionGroup::~MotionGroup() {
    detach();
}

void MotionGroup::detach() {
    auto *host = static_cast<MotionHost *>(owner_.data());
    clearConsumers();
    owner_.clear();
    if (host && running_) {
        running_ = false;
        host->record(id_, QStringLiteral("Disposed"));
    }
}

void MotionGroup::advance(Time now) {
    if (path_) {
        for (auto &axis : *path_)
            axis.advance(now);
        return;
    }
    if (delayed_ && now >= reveal_) {
        delayed_ = false;
        parts_[Text].retarget(reveal_, textGoal_);
    }
    for (auto &part : parts_)
        part.advance(now);
}

void MotionGroup::publish(Time now) {
    QVariantMap frame;
    frame.insert("requestId", id_);
    frame.insert("timeNs", QString::number(std::chrono::duration_cast<std::chrono::nanoseconds>(
        now.time_since_epoch()).count()));
    if (path_) {
        const auto &axes = *path_;
        const auto x = axes[0].state(), y = axes[1].state();
        const auto w = axes[2].state(), h = axes[3].state();
        frame.insert("windowRect", QRectF(x.value, y.value, w.value, h.value));
        frame.insert("originVelocity", QPointF(x.velocity, y.velocity));
        frame.insert("sizeVelocity", QPointF(w.velocity, h.velocity));
        snapshot_.swap(frame);
        return;
    }
    frame.insert("caption", delayed_ || parts_[Text].state().value == 0 ? QString{} : caption_);
    for (int i = 0; i < Count; ++i)
        frame.insert(names[i], parts_[i].state().value);
    snapshot_.swap(frame);
}

void MotionGroup::setPurpose(MotionPolicy::Purpose purpose) {
    if (purpose < MotionPolicy::Transition || purpose > MotionPolicy::LongOperation || purpose == deadline_.purpose)
        return;
    deadline_.purpose = purpose;
    if (auto *host = static_cast<MotionHost *>(owner_.data()))
        deadline_.restart(host->timestamp());
    emit purposeChanged();
}

QString MotionGroup::retarget(const QVariantMap &targets, const QString &caption, int delayMs) {
    auto *host = static_cast<MotionHost *>(owner_.data());
    if (path_ || !host || host->closing_ || delayMs < 0 || targets.size() != Count)
        return {};
    std::array<double, Count> goals;
    for (int i = 0; i < Count; ++i) {
        bool ok = false;
        goals[i] = targets.value(names[i]).toDouble(&ok);
        if (!ok || !std::isfinite(goals[i]) || goals[i] < 0 || goals[i] > 1)
            return {};
    }
    if (running_ && caption == caption_ && delayMs == delayMs_) {
        bool same = std::abs(goals[Text] - textGoal_) <= Spring::tolerance;
        for (int i = 0; i < Count; ++i)
            same = same && (i == Text || parts_[i].sameTarget(goals[i]));
        if (same)
            return id_;
    }
    delayMs_ = delayMs;
    const auto now = host->timestamp();
    if (running_)
        advance(now);
    // A delay is owned by this generation. No queued timer can later revive it.
    if (caption != caption_)
        parts_[Text] = Spring(now);
    caption_ = caption;
    textGoal_ = goals[Text];
    delayed_ = delayMs > 0 && textGoal_ > 0 && parts_[Text].state().value == 0;
    reveal_ = now + std::chrono::milliseconds(delayMs);
    for (int i = 0; i < Count; ++i)
        parts_[i].retarget(now, i == Text && delayed_ ? 0 : goals[i]);
    return submit(now);
}

QString MotionGroup::retargetPath(QRectF initial, QRectF destination) {
    return pathCommand(initial, destination, 25, false);
}

QString MotionGroup::morphPath(QRectF initial, QRectF destination, double frequency) {
    return pathCommand(initial, destination, frequency, true);
}

QString MotionGroup::pathCommand(QRectF initial, QRectF destination, double frequency, bool resetIdle) {
    auto *host = static_cast<MotionHost *>(owner_.data());
    auto valid = [](QRectF rect) {
        constexpr double limit = std::numeric_limits<float>::max() / 4;
        return rect.width() >= 0 && rect.height() >= 0 && rect.width() <= limit
            && rect.height() <= limit && std::abs(rect.x()) <= limit && std::abs(rect.y()) <= limit;
    };
    const bool initialize = !path_ || (resetIdle && !running_);
    if (!std::isfinite(frequency) || frequency <= 0 || frequency > std::numeric_limits<float>::max()
        || !host || host->closing_ || (!path_ && !id_.isEmpty()) || !valid(destination)
        || (initialize && !valid(initial)))
        return {};
    const std::array goals{destination.x(), destination.y(), destination.width(), destination.height()};
    if (running_ && path_) {
        bool same = path_->front().frequency() == frequency;
        for (size_t i = 0; i < goals.size(); ++i)
            same = same && (*path_)[i].sameTarget(goals[i]);
        if (same)
            return id_;
    }
    const auto now = host->timestamp();
    if (initialize) {
        path_.emplace(std::array{Spring::atPixel(now, initial.x()), Spring::atPixel(now, initial.y()),
                                 Spring::atPixel(now, initial.width()), Spring::atPixel(now, initial.height())});
    } else {
        // Sample the old trajectory once, including axes whose goals stay put.
        advance(now);
    }
    for (size_t i = 0; i < goals.size(); ++i) {
        (*path_)[i].tune(now, frequency);
        (*path_)[i].retarget(now, goals[i]);
    }
    return submit(now);
}

QString MotionGroup::submit(Time now) {
    auto *host = static_cast<MotionHost *>(owner_.data());
    const QString previous = running_ ? id_ : QString{};
    const QString current = QString::number(++host->issued_);
    clearConsumers();
    id_ = current;
    started_ = now;
    deadline_.restart(now);
    running_ = true;
    if (host->policy() != MotionPolicy::Full) {
        finish(now, QStringLiteral("Skipped"));
        return current;
    }
    publish(now);
    host->requestFrame();
    QPointer<MotionGroup> guard(this);
    if (!previous.isEmpty())
        host->record(previous, QStringLiteral("Superseded"), this);
    else
        host->notifyActivity();
    if (guard && id_ == current && running_)
        emit changed();
    return current;
}

void MotionGroup::sample(Time now) {
    if (!running_ || now < started_)
        return;
    advance(deadline_.sampleTime(now));
    publish(now);
    const auto moving = [](const auto &p) { return p.active(); };
    if (delayed_ || (path_ ? std::any_of(path_->begin(), path_->end(), moving)
                           : std::any_of(parts_.begin(), parts_.end(), moving))) {
        if (deadline_.expired(now)) {
            qWarning() << "Hics.Motion timeout group" << id_;
            finish(now, QStringLiteral("Skipped"));
            return;
        }
        emit changed();
        return;
    }
    clearConsumers();
    running_ = false;
    const auto done = id_;
    QPointer<MotionGroup> guard(this);
    static_cast<MotionHost *>(owner_.data())->record(done, QStringLiteral("Settled"), this);
    if (guard && id_ == done)
        emit changed();
}

void MotionGroup::clearConsumers() {
    for (auto &connection : consumers_) {
        if (connection)
            disconnect(connection);
        connection = {};
    }
}

bool MotionGroup::watchOptional(const QString &request, const QString &channel, QObject *consumer) {
    if (!running_ || path_ || request != id_ || !consumer || consumer->thread() != thread()
        || (channel != "text" && channel != "actions"))
        return false;
    const auto part = channel == "text" ? Text : Actions;
    auto &connection = consumers_[part];
    if (connection)
        disconnect(connection);
    connection = connect(consumer, &QObject::destroyed, this, [this, request, part] {
        auto *host = static_cast<MotionHost *>(owner_.data());
        if (!host || !running_ || id_ != request)
            return;
        // Never emit a completion from the delegate destructor. The next
        // host sample publishes all remaining channels at one timestamp.
        parts_[part] = Spring(host->timestamp());
        if (part == Text) {
            delayed_ = false;
            textGoal_ = 0;
            caption_.clear();
        }
        host->requestFrame();
    });
    return bool(connection);
}

void MotionGroup::cancel() {
    if (auto *host = static_cast<MotionHost *>(owner_.data()))
        finish(host->timestamp(), QStringLiteral("Cancelled"));
}

void MotionGroup::finish(Time now, const QString &result, bool notify) {
    if (!running_)
        return;
    clearConsumers();
    delayed_ = running_ = false;
    if (path_) {
        for (auto &axis : *path_)
            axis.finish();
    } else {
        parts_[Text].retarget(now, textGoal_);
        for (auto &part : parts_)
            part.finish();
    }
    publish(now);
    const auto done = id_;
    QPointer<MotionGroup> guard(this);
    static_cast<MotionHost *>(owner_.data())->record(done, result, this);
    if (notify && guard && id_ == done)
        emit changed();
}
