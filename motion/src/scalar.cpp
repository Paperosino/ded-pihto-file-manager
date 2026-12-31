#include "scalar.h"
#include <QPointer>

void MotionScalar::setTarget(double goal) {
    if (goal == target())
        return;
    if (spring_.retarget(hics::motion::Clock::now(), goal) == hics::motion::Step::invalid) {
        qWarning("MotionScalar requires a finite target between zero and one");
        return;
    }
    QPointer<MotionScalar> guard(this);
    emit targetChanged();
    if (guard)
        emit sampled();
}

void MotionScalar::sample() {
    if (active()) {
        spring_.advance(hics::motion::Clock::now());
        emit sampled();
    }
}
