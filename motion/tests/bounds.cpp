#include "bounds.h"
#include "offset.h"
#include <bit>
#include <cmath>
#include <iostream>
#include <random>
#include <stdexcept>

using namespace hics::motion;
using namespace std::chrono_literals;

int main() {
    MotionBounds b;
    constexpr double huge = std::numeric_limits<double>::max();
    constexpr double inf = std::numeric_limits<double>::infinity();
    constexpr double nan = std::numeric_limits<double>::quiet_NaN();
    for (double bad : {0., -1., -huge, inf, -inf, nan}) {
        try {
            Spring invalid({}, bad);
            return 1;
        } catch (const std::invalid_argument &) {}
    }
    MotionCoordinate channel;
    channel.setTarget(42);
    channel.skip();
    MotionOffset offset;
    offset.setChannel(&channel);
    offset.setTravel({1, 2});
    for (double bad : {huge, -huge, inf, -inf, nan}) {
        channel.setTarget(bad);
        offset.setTravel({bad, 2});
        if (channel.active() || channel.target() != 42 || offset.travel() != QPointF(1, 2))
            return 2;
        Spring p({}, Unit::LogicalPixel), control({}, Unit::LogicalPixel);
        p.retarget({}, -100);
        control.retarget({}, -100);
        if (p.retarget(Clock::time_point(10ms), bad) != Step::invalid)
            return 3;
        for (auto time : {11ms, 40ms, 500ms}) {
            if (p.advance(Clock::time_point(time)) != control.advance(Clock::time_point(time))
                || p.state().value != control.state().value || p.state().velocity != control.state().velocity)
                return 4;
        }
    }
    channel.setTarget(-20);
    channel.skip();
    QMatrix4x4 matrix;
    offset.applyTo(&matrix);
    if (matrix(0, 3) != -20 || matrix(1, 3) != -40)
        return 5;

    std::mt19937_64 random(6006);
    auto draw = [&]() {
        switch (random() % 8) {
        case 0: return nan;
        case 1: return inf;
        case 2: return -inf;
        case 3: return std::bit_cast<double>(random());
        default: return double(random() % 10000) / 100 - 25;
        }
    };
    b.setRequestedSize({30, 20});
    b.setRequestedRadius(9);
    b.setRequestedOpacity(0.5);
    for (int i = 0; i < 50000; ++i) {
        const double w = draw(), h = draw(), r = draw(), alpha = draw();
        b.setRequestedSize({w, h});
        b.setRequestedRadius(r);
        b.setRequestedOpacity(alpha);
        if (!(b.width() >= 0 && b.height() >= 0 && std::isfinite(float(b.width()))
              && std::isfinite(float(b.height())) && b.opacity() >= 0 && b.opacity() <= 1
              && b.radius() >= 0 && b.radius() <= b.width()/2 && b.radius() <= b.height()/2))
            return 6;
        if ((!std::isfinite(r) && b.requestedRadius() != 9)
            || (!std::isfinite(alpha) && b.opacity() != 0.5)
            || ((!std::isfinite(w) || !std::isfinite(h)) && b.requestedSize() != QSizeF(30, 20)))
            return 7;
        b.setRequestedSize({30, 20});
        b.setRequestedRadius(9);
        b.setRequestedOpacity(0.5);
        if (b.width() != 30 || b.height() != 20 || b.radius() != 9 || b.opacity() != 0.5)
            return 8;
    }
    b.setRequestedSize({-1, 10});
    b.setRequestedOpacity(-1);
    if (b.width() != 0 || b.radius() != 0 || b.opacity() != 0)
        return 9;
    b.setRequestedSize({50, 10});
    b.setRequestedOpacity(2);
    if (b.radius() != 5 || b.opacity() != 1)
        return 10;
    std::cout << "PASS 50000 extremes and recovery frames, seed 6006\n";
}
