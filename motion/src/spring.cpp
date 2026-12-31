#include <hics/motion/spring.h>
#include <algorithm>
#include <cmath>
#include <limits>
#include <stdexcept>

namespace hics::motion {
Spring::Spring(Clock::time_point start, double frequency)
    : Spring(start, Unit::Fraction, frequency) {}

Spring::Spring(Clock::time_point start, Unit unit, double frequency)
    : last_(start), frequency_(frequency), unit_(unit) {
    if (!std::isfinite(frequency) || frequency <= 0)
        throw std::invalid_argument("angular frequency must be finite and positive");
}

Spring Spring::atPixel(Clock::time_point start, double position) {
    Spring spring(start, Unit::LogicalPixel);
    if (!std::isfinite(position) || std::abs(position) > std::numeric_limits<float>::max())
        throw std::invalid_argument("invalid pixel origin");
    spring.target_ = spring.state_.value = position;
    return spring;
}

Spring Spring::released(Clock::time_point start, State state, bool endpoint) {
    if (!std::isfinite(state.value) || state.value < 0 || state.value > 1
        || !std::isfinite(state.velocity) || std::abs(state.velocity) > 30)
        throw std::invalid_argument("invalid gesture state");
    Spring spring(start, 30);
    spring.target_ = endpoint;
    spring.state_ = state;
    spring.active_ = state.value != endpoint || state.velocity != 0;
    return spring;
}

bool Spring::tune(Clock::time_point now, double frequency) {
    if (!std::isfinite(frequency) || frequency <= 0 || frequency > std::numeric_limits<float>::max() || frequency == frequency_)
        return false;
    const auto result = advance(now);
    if (result == Step::backward || result == Step::invalid)
        return false;
    frequency_ = frequency;
    return true;
}

void Spring::snapFraction(Clock::time_point now, double goal) {
    if (now < last_ || unit_ != Unit::Fraction || !std::isfinite(goal) || goal < 0 || goal > 1)
        return;
    last_ = now;
    target_ = goal;
    finish();
}

void Spring::fadeOpacity() {
    if (unit_ != Unit::Fraction || !active_)
        return;
    if (state_.value == target_) {
        finish();
        return;
    }
    fadeLeft_ = std::chrono::milliseconds(80);
    state_.velocity = (target_ - state_.value) / std::chrono::duration<double>(fadeLeft_).count();
}

Step Spring::advance(Clock::time_point now) {
    if (now < last_)
        return Step::backward;
    if (!active_) {
        last_ = now;
        return Step::idle;
    }
    if (last_ == now)
        return Step::running;

    if (fadeLeft_ > Clock::duration::zero()) {
        if (last_ <= Clock::time_point::max() - fadeLeft_ && now >= last_ + fadeLeft_) {
            last_ = now;
            finish();
            return Step::settled;
        }
        const auto elapsed = now - last_;
        fadeLeft_ -= elapsed;
        state_.value = target_ - state_.velocity * std::chrono::duration<double>(fadeLeft_).count();
        last_ = now;
        return Step::running;
    }

    // Subtract after conversion to avoid overflowing signed tick counts.
    using Seconds = std::chrono::duration<long double>;
    const double dt = (Seconds(now.time_since_epoch()) - Seconds(last_.time_since_epoch())).count();
    const double t = frequency_ * dt;
    const double decay = std::exp(-t);
    State next{target_, 0};
    if (decay > 0) {
        const double a = state_.value - target_;
        const double b = state_.velocity + frequency_ * a;
        next = {target_ + (a + b * dt) * decay, (state_.velocity - b * t) * decay};
        if (!std::isfinite(next.value) || !std::isfinite(next.velocity))
            return Step::invalid;
    }
    last_ = now;
    const bool pixels = unit_ == Unit::LogicalPixel;
    if (std::abs(next.value - target_) <= (pixels ? 0.25 : tolerance)
        && std::abs(next.velocity) <= (pixels ? 2.0 : 0.02)) {
        state_ = {target_, 0};
        active_ = false;
        return Step::settled;
    }
    state_ = next;
    return Step::running;
}

Step Spring::retarget(Clock::time_point now, double goal) {
    if (!std::isfinite(goal) || (unit_ == Unit::Fraction && (goal < 0 || goal > 1)))
        return Step::invalid;
    // Bound the products of frequency, displacement and velocity before
    // accepting a goal. A finite double can still overflow on the next step.
    if (unit_ == Unit::LogicalPixel
        && std::abs(goal) > (std::numeric_limits<double>::max() / 16) / std::max(1.0, frequency_))
        return Step::invalid;
    if (now < last_)
        return Step::backward;
    // Repeated commands are not frame samples. Preserve the integration origin.
    if (sameTarget(goal))
        return active_ ? Step::running : Step::idle;
    const Step result = advance(now);
    if (result == Step::invalid || result == Step::backward)
        return result;
    fadeLeft_ = {};
    target_ = goal;
    active_ = state_.value != goal || state_.velocity != 0;
    return active_ ? Step::running : Step::idle;
}
} // namespace hics::motion
