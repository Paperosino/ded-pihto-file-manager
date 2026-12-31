#include <hics/motion/spring.h>
#include <cmath>
#include <iostream>
#include <limits>
#include <stdexcept>

using namespace hics::motion;
using namespace std::chrono_literals;

static void require(bool valid, const char* message) {
    if (!valid)
        throw std::runtime_error(message);
}

int main() {
    const Clock::time_point start{};
    Spring motion(start);
    require(motion.advance(start) == Step::idle, "not idle");
    motion.retarget(start, 1);
    require(motion.advance(start) == Step::running, "zero step");
    motion.advance(start + 40ms);
    const auto sample = motion.state();
    require(std::abs(sample.value - (1 - 2 / std::exp(1.0))) < 1e-12, "position");
    require(std::abs(sample.velocity - 25 / std::exp(1.0)) < 1e-12, "velocity");
    require(motion.advance(start) == Step::backward, "clock regression");
    require(motion.retarget(start + 40ms, std::numeric_limits<double>::quiet_NaN()) ==
                Step::invalid && motion.target() == 1, "invalid target");
    motion.retarget(start + 40ms, 0);
    require(motion.state().value == sample.value && motion.state().velocity == sample.velocity,
            "discontinuous reversal");
    require(motion.advance(start + 2s) == Step::settled && !motion.active() &&
            motion.state().value == 0 && motion.state().velocity == 0, "failed to settle");
    std::cout << "PASS idle time position velocity reversal invalid settle\n";
}
