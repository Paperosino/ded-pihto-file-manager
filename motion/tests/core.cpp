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
    for (bool jitter : {false, true}) {
        Spring reference(start), repeated(start);
        reference.retarget(start, 0.5);
        repeated.retarget(start, 0.5);
        int settled = 0;
        for (int i = 1; i <= 120; ++i) {
            const auto before = repeated.state();
            const auto goal = jitter ? (i % 2 ? 0.502 : 0.498) : 0.5;
            const auto frame = start + i * 5ms;
            const auto status = repeated.retarget(frame - 1ms, goal);
            require(status == (reference.active() ? Step::running : Step::idle), "duplicate status");
            require(repeated.target() == 0.5 && repeated.state().value == before.value &&
                    repeated.state().velocity == before.velocity, "duplicate moved the spring");
            const auto step = reference.advance(frame);
            require(repeated.advance(frame) == step && repeated.state().value == reference.state().value &&
                    repeated.state().velocity == reference.state().velocity, "changed frame trajectory");
            if (step == Step::settled)
                settled = i;
        }
        require(settled > 0 && settled < 120 && !repeated.active(), "duplicates delayed settlement");
        require(repeated.retarget(start + 601ms, std::nextafter(0.502, 1.0)) == Step::running,
                "distinct target ignored");
        std::cout << "120 commands jitter=" << jitter << " settled_ms=" << settled * 5 << '\n';
    }
    require(motion.retarget(start + 2s, -0.001) == Step::invalid, "invalid near endpoint");
    require(motion.retarget(start, 0) == Step::backward, "duplicate hid clock regression");
    std::cout << "PASS idle time position velocity reversal invalid settle\n";
}
