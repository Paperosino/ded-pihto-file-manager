#pragma once
#include "policy.h"
#include <hics/motion/spring.h>

// Only visual transitions have a fixed lifetime. Use the host frame clock,
// never a queued timer that could fire in another request generation.
class MotionDeadline {
    using Time = hics::motion::Clock::time_point;
    static constexpr auto limit = std::chrono::milliseconds(1500);
    Time start_{};

public:
    MotionPolicy::Purpose purpose = MotionPolicy::Transition;
    void restart(Time now) { start_ = now; }
    bool expired(Time now) const {
        return purpose == MotionPolicy::Transition && start_ <= Time::max() - limit
            && now >= start_ + limit;
    }
    Time sampleTime(Time now) const { return expired(now) ? start_ + limit : now; }
};
