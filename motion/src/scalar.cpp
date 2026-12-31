#include "scalar.h"
#include "host.h"
#include <QDebug>
#include <limits>
#include <cmath>

MotionScalar::~MotionScalar() {
    disposing_ = true;
    complete(QStringLiteral("Disposed"));
}

void MotionScalar::complete(const QString &outcome) {
    if (!pending_)
        return;
    pending_ = false;
    if (auto *owner = static_cast<MotionHost *>(host_.data()))
        owner->record(id_, outcome);
}

void MotionScalar::finish(const QString &outcome) {
    if (!active() && !pending_)
        return;
    spring_.finish();
    presented_ = spring_.state();
    QPointer<MotionScalar> guard(this);
    complete(outcome);
    if (guard)
        emit sampled();
}

void MotionScalar::cancel() { finish(QStringLiteral("Cancelled")); }
void MotionScalar::skip() { finish(QStringLiteral("Skipped")); }

hics::motion::Clock::time_point MotionScalar::timestamp() const {
    auto *owner = static_cast<MotionHost *>(host_.data());
    return owner ? owner->timestamp() : hics::motion::Clock::now();
}

void MotionScalar::setPurpose(MotionPolicy::Purpose purpose) {
    if (purpose < MotionPolicy::Transition || purpose > MotionPolicy::LongOperation || purpose == deadline_.purpose)
        return;
    deadline_.purpose = purpose;
    deadline_.restart(timestamp());
    emit purposeChanged();
}

void MotionScalar::setFrequency(double frequency) {
    const bool running = active();
    if (!spring_.tune(timestamp(), frequency))
        return;
    presented_ = spring_.state();
    QPointer<MotionScalar> guard(this);
    if (running && !active())
        complete(QStringLiteral("Settled"));
    if (guard)
        emit frequencyChanged();
    if (guard && running)
        emit sampled();
}

void MotionScalar::setTarget(double goal) {
    if (disposing_ || spring_.sameTarget(goal))
        return;
    if (!std::isfinite(goal) || std::abs(goal) > std::numeric_limits<float>::max()) {
        qWarning("Motion target outside the scene graph range");
        return;
    }
    const bool running = active();
    const auto now = timestamp();
    if (spring_.retarget(now, goal) == hics::motion::Step::invalid) {
        qWarning("Invalid motion target for channel unit");
        return;
    }
    deadline_.restart(now);
    if (!active())
        presented_ = spring_.state();
    QPointer<MotionScalar> guard(this);
    if (auto *owner = static_cast<MotionHost *>(host_.data()))
        owner->begin(this);
    if (guard)
        emit targetChanged();
    // The active property shares the sample notification. Retargeting an
    // already moving channel must not publish intermediate geometry.
    if (guard && (running != active() || !active()))
        emit sampled();
}

void MotionScalar::sample() {
    sampleAt(timestamp());
}

void MotionScalar::sampleAt(hics::motion::Clock::time_point now) {
    if (active()) {
        spring_.advance(deadline_.sampleTime(now));
        if (active() && deadline_.expired(now)) {
            qWarning() << "Hics.Motion timeout scalar" << id_;
            finish(QStringLiteral("Skipped"));
            return;
        }
        presented_ = spring_.state();
        QPointer<MotionScalar> guard(this);
        if (!active())
            complete(QStringLiteral("Settled"));
        if (guard)
            emit sampled();
    }
}

void MotionScalar::releaseGesture(double value, double velocity, bool endpoint) {
    const auto now = timestamp();
    const auto previous = frequency();
    spring_ = hics::motion::Spring::released(now, {value, velocity}, endpoint);
    deadline_.restart(now);
    presented_ = spring_.state();
    QPointer<MotionScalar> guard(this);
    if (auto *owner = static_cast<MotionHost *>(host_.data()))
        owner->begin(this);
    if (guard && frequency() != previous)
        emit frequencyChanged();
    if (guard)
        emit targetChanged();
    if (guard)
        emit sampled();
}
