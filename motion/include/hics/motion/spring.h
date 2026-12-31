#pragma once

#include <chrono>

namespace hics::motion {
using Clock = std::chrono::steady_clock;
struct State {
    double value = 0;
    double velocity = 0;
};
enum class Step { idle, running, settled, backward, invalid };

// A caller supplies one shared monotonic time point for a whole frame.
enum class Unit { Fraction, LogicalPixel };
class Spring {
public:
    explicit Spring(Clock::time_point start, double frequency = 25.0);
    Spring(Clock::time_point start, Unit unit, double frequency = 25.0);
    static Spring atPixel(Clock::time_point start, double position);
    static Spring released(Clock::time_point start, State state, bool endpoint);
    static constexpr double tolerance = 0.002;
    [[nodiscard]] bool sameTarget(double goal) const {
        if (unit_ == Unit::LogicalPixel)
            return goal >= target_ - 0.25 && goal <= target_ + 0.25;
        return goal >= 0 && goal <= 1 && goal >= target_ - tolerance && goal <= target_ + tolerance;
    }
    // Change clock domains on attachment without changing physical state.
    void rebaseTime(Clock::time_point now) { last_ = now; }
    void snapFraction(Clock::time_point now, double goal);
    void fadeOpacity();
    void finish() { fadeLeft_ = {}; state_ = {target_, 0}; active_ = false; }
    double frequency() const { return frequency_; }
    bool tune(Clock::time_point now, double frequency);
    Step advance(Clock::time_point now);
    Step retarget(Clock::time_point now, double goal);
    [[nodiscard]] State state() const { return state_; }
    [[nodiscard]] double target() const { return target_; }
    [[nodiscard]] bool active() const { return active_; }

private:
    Clock::time_point last_;
    Clock::duration fadeLeft_{};
    double frequency_;
    State state_;
    double target_ = 0;
    bool active_ = false;
    Unit unit_;
};
} // namespace hics::motion
