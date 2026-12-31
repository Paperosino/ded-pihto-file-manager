#include <hics/motion/spring.h>
#include <algorithm>
#include <cmath>
#include <iostream>
#include <stdexcept>

using namespace hics::motion;
using namespace std::chrono_literals;

namespace {
// Independent numerical oracle: integrate x'' + 2 w x' + w² (x - goal) = 0.
// No closed-form update or production integrator is used here.
struct Point {
    long double x, v;
    Point step(Point derivative, long double dt) const {
        return {x + dt * derivative.x, v + dt * derivative.v};
    }
};

Point integrate(Point p, long double w, long double goal) {
    constexpr long double h = 0.01L / 128;
    const auto slope = [=](Point q) {
        return Point{q.v, w * w * (goal - q.x) - 2 * w * q.v};
    };
    for (int i = 0; i < 128; ++i) {
        const auto a = slope(p);
        const auto b = slope(p.step(a, h / 2));
        const auto c = slope(p.step(b, h / 2));
        const auto d = slope(p.step(c, h));
        p = p.step({a.x + 2*b.x + 2*c.x + d.x, a.v + 2*b.v + 2*c.v + d.v}, h / 6);
    }
    return p;
}

struct Error {
    long double dx = 0, dv = 0;
    void check(State actual, Point expected) {
        const auto x = std::abs(actual.value - expected.x);
        const auto v = std::abs(actual.velocity - expected.v);
        if (!(x <= 1e-6L && v <= 1e-6L))
            throw std::runtime_error("position or velocity outside tolerance");
        dx = std::max(dx, x);
        dv = std::max(dv, v);
    }
};

void check(double frequency, double goal, bool moving, Error &partition, Error &oracle) {
    const Clock::time_point start{};
    Spring single(start, frequency);
    if (moving) {
        single.retarget(start, 1);
        single.advance(start + 50ms);
        if (!(single.state().velocity > 0))
            throw std::runtime_error("missing initial velocity");
    }
    const auto origin = start + 50ms;
    if (single.retarget(origin, goal) != Step::running)
        throw std::runtime_error("initial command rejected");
    Spring hundred = single;
    Point reference{single.state().value, single.state().velocity};
    single.advance(origin + 1s);
    for (int i = 1; i <= 100; ++i) {
        const auto status = hundred.advance(origin + i * 10ms);
        reference = integrate(reference, frequency, goal);
        if (std::abs(reference.x - goal) <= 0.002L && std::abs(reference.v) <= 0.02L)
            reference = {goal, 0};
        oracle.check(hundred.state(), reference);
        if (status == Step::backward || status == Step::invalid)
            throw std::runtime_error("invalid forward step");
    }
    partition.check(single.state(), {hundred.state().value, hundred.state().velocity});
    if (single.active() != hundred.active() || single.active() != (frequency <= 3))
        throw std::runtime_error("unexpected settlement");
}
}

int main() {
    Error partition, oracle;
    // The slow cases are still moving at 1 s. Snapping cannot hide a partition error.
    for (double frequency : {0.5, 1.0, 3.0, 20.0, 25.0, 30.0, 34.0, 48.0}) {
        check(frequency, 1, false, partition, oracle);
        check(frequency, 0.375, false, partition, oracle);
        check(frequency, 0.75, true, partition, oracle);
    }
    std::cout << "24 cases, 1 vs 100 steps, max dx=" << partition.dx << " dv=" << partition.dv
              << "\n2400 RK4 comparisons, max dx=" << oracle.dx << " dv=" << oracle.dv << '\n';
}
