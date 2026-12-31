#include "scalar.h"
#include "host.h"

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

void MotionScalar::setTarget(double goal) {
    if (disposing_ || spring_.sameTarget(goal))
        return;
    const bool running = active();
    if (spring_.retarget(hics::motion::Clock::now(), goal) == hics::motion::Step::invalid) {
        qWarning("MotionScalar requires a finite target between zero and one");
        return;
    }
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
    if (active()) {
        spring_.advance(hics::motion::Clock::now());
        presented_ = spring_.state();
        QPointer<MotionScalar> guard(this);
        if (!active())
            complete(QStringLiteral("Settled"));
        if (guard)
            emit sampled();
    }
}
