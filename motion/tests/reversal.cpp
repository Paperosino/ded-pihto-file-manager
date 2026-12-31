#include <hics/motion/spring.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <iostream>
#include <stdexcept>

using namespace hics::motion;
using namespace std::chrono_literals;

namespace {
struct Point {
    long double x, v;
};

// Transition matrix of the critically damped system, evaluated independently
// of the production spring and without its endpoint settling rule.
Point project(Point p, long double goal, long double w, long double seconds) {
    const auto t = w * seconds;
    const auto decay = std::exp(-t);
    return {goal + decay * ((1 + t) * (p.x - goal) + seconds * p.v),
            decay * ((1 - t) * p.v - w * t * (p.x - goal))};
}

struct Errors {
    double jumpX = 0, jumpV = 0;
    long double dx = 0, dv = 0, position = 0;
    int count = 0;

    void compare(State state, Point p) {
        const auto x = std::abs(state.value - p.x);
        const auto v = std::abs(state.velocity - p.v);
        if (!(x <= 1e-6L && v <= 1e-6L))
            throw std::runtime_error("analytic state mismatch");
        dx = std::max(dx, x);
        dv = std::max(dv, v);
    }
};

void sequence(double frequency, bool descending, std::array<int, 3> percentages,
              std::array<Errors, 3> &errors) {
    Clock::time_point now{};
    Spring channel(now, frequency);
    if (descending) {
        channel.retarget(now, 1);
        channel.finish();
    }
    Point p{channel.state().value, 0};
    double goal = descending ? 0 : 1;
    channel.retarget(now, goal);
    for (size_t i = 0; i < percentages.size(); ++i) {
        auto &error = errors[i];
        // Measure distance along this leg, not a fraction of wall time.
        const auto crossing = p.x + (goal - p.x) * percentages[i] / 100;
        long double low = 0, high = 1;
        for (int j = 0; j < 60; ++j) {
            const auto mid = (low + high) / 2;
            if ((project(p, goal, frequency, mid).x < crossing) == (goal == 1))
                low = mid;
            else
                high = mid;
        }
        const auto elapsed = std::chrono::round<Clock::duration>(std::chrono::duration<long double>(high));
        const auto command = now + elapsed;
        p = project(p, goal, frequency, std::chrono::duration<long double>(elapsed).count());
        error.position = std::max(error.position, std::abs(p.x - crossing));
        if (error.position > 1e-6L || p.v * (goal - p.x) <= 0)
            throw std::runtime_error("missed moving crossing");

        // The last presentation frame precedes the command. Only the control
        // samples the old target at the command time.
        channel.advance(now + elapsed / 2);
        auto control = channel;
        if (control.advance(command) != Step::running)
            throw std::runtime_error("early settlement");
        const auto before = control.state();
        error.compare(before, p);
        goal = 1 - goal;
        if (channel.retarget(command, goal) != Step::running || channel.target() != goal)
            throw std::runtime_error("reversal rejected");
        const auto after = channel.state();
        error.compare(after, p);
        error.jumpX = std::max(error.jumpX, std::abs(after.value - before.value));
        error.jumpV = std::max(error.jumpV, std::abs(after.velocity - before.velocity));
        if (error.jumpX > 1e-6 || error.jumpV > 1e-6)
            throw std::runtime_error("discontinuous reversal");
        auto probe = channel;
        probe.advance(command + 1us);
        error.compare(probe.state(), project(p, goal, frequency, 1e-6L));
        ++error.count;
        now = command;
    }
    channel.advance(now + 1s);
    if (channel.active() || channel.state().value != goal || channel.state().velocity != 0)
        throw std::runtime_error("incorrect final destination");
}
}

int main() {
    std::array<Errors, 3> errors{};
    for (double w : {20., 25., 30., 34., 48.})
        for (bool descending : {false, true})
            for (int a : {10, 50, 90})
                for (int b : {10, 50, 90})
                    for (int c : {10, 50, 90})
                        sequence(w, descending, {a, b, c}, errors);
    for (const auto &e : errors) {
        if (e.count != 270)
            return 1;
        std::cout << e.count << " turns: max jumps " << e.jumpX << " " << e.jumpV
                  << ", reference errors " << e.dx << " " << e.dv
                  << ", crossing error " << e.position << '\n';
    }
}
